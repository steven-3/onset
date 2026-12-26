import Foundation
import Observation

/// The dictation the Onset app runs, as the keyboard sees it. It starts and ends there on request,
/// and one that began in the app is followed from wherever it is, until another keyboard shows it.
/// If the app dies, the words it showed last are the result.
@Observable
final class RemoteSession: Dictating {
    struct Parts {
        var folder = LinkFolder.shared
        var signals: any Signals = DarwinSignals()
        var timing = LinkTiming()
        /// The text field is for a password, a one-time code or a card number. Words that were spoken
        /// for such a field go into no other.
        var isFieldPrivate: () -> Bool = { false }
    }

    private(set) var phase = DictationSession.Phase.idle
    private(set) var words = HeardWords()
    private(set) var levels: [Float] = []
    private(set) var seconds = 0.0
    /// The mode of the dictation that runs, which may have begun in the app.
    private(set) var mode = ""
    var isActive: Bool { run != nil }

    /// Whoever sets this shows the words, and the dictation is this keyboard's from then on.
    @ObservationIgnored var onWords: ((String) -> Void)? {
        didSet { if onWords != nil { claim() } }
    }
    @ObservationIgnored var onFinish: ((DictationResult) -> Void)? {
        // On the next turn: whoever sets this may still be setting itself up.
        didSet { if waiting != nil { Task { deliverWaiting() } } }
    }

    private struct Run {
        let id: UUID
        let since = LinkClock.now
        /// Started or shown here. The app has a keyboard only then: one that merely follows may be
        /// behind the app, and iOS stops it at any moment.
        var isOurs = false
        var isPrivate = false
        /// The app process that runs it, once that process showed it.
        var launch: UUID?
        var stoppedAt: Double?
        var problem: ListeningProblem?
    }
    private var run: Run?

    @ObservationIgnored private let parts: Parts
    @ObservationIgnored private let pulse: Pulse
    @ObservationIgnored private var listening: AnyObject?
    @ObservationIgnored private var ticking: Task<Void, Never>?
    /// Finished before anybody asked for it.
    @ObservationIgnored private var waiting: Waiting?
    private struct Waiting {
        let id: UUID
        let result: DictationResult
        let isOurs: Bool
        let isPrivate: Bool
        /// `LinkClock` time.
        let at: Double
    }
    @ObservationIgnored private var note: AppNote?

    convenience init() { self.init(Parts()) }

    init(_ parts: Parts) {
        self.parts = parts
        pulse = Pulse(folder: parts.folder, file: .keyboardPulse, launch: UUID())
        listening = parts.signals.listen(for: .appWrote) { [weak self] in self?.look() }
        look()
    }

    /// The app has its microphone open and takes a dictation without being opened.
    var isAvailable: Bool { beat.map { $0.isReady } ?? false }

    func start(mode: String) {
        guard run == nil else { return }
        waiting = nil
        let id = UUID()
        begin(id, mode: mode)
        run?.isOurs = true
        pulse.run(every: parts.timing.restingBeat)
        phase = .starting
        if !isAvailable {
            run?.problem = .needsApp
        } else if !ask(.start(mode: mode), id) {
            run?.problem = .fullAccessNeeded
        }
    }

    func stop() {
        guard let run, run.stoppedAt == nil else { return }
        claim()
        self.run?.stoppedAt = LinkClock.now
        phase = .finishing
        ask(.stop, run.id)
    }

    @discardableResult
    func cancel() -> String {
        guard let run else { return "" }
        close()
        phase = .idle
        ask(.cancel, run.id)
        return words.text
    }

    func dismiss() {
        if case .failed = phase { phase = .idle }
    }

    /// Reads what the app wrote. Call it when the keyboard comes back on screen: a signal sent while
    /// iOS had the keyboard suspended is lost.
    func look() {
        // The beat first. An app that is done writes the result, and then falls silent.
        let beat = beat
        if beat == nil || beat?.revision != note?.revision || beat?.launch != note?.launch {
            note = parts.folder.read(AppNote.self, from: .app)
        }
        guard var run else { return follow(beat) }
        if !run.isOurs, isTaken(run.id) || run.isPrivate && !parts.isFieldPrivate() {
            // Another keyboard has it, or this one is over another field by now.
            close()
            phase = .idle
            return
        }
        if let problem = run.problem { return give(up: run, problem) }

        if let dictation = note?.dictation, dictation.id == run.id {
            run.launch = note?.launch
            self.run = run
            show(dictation)
            if let end = dictation.end { return finish(run.id, end.result(mode: dictation.mode), at: end.at) }
        } else if run.launch != nil {
            if note?.launch == run.launch {
                // Cancelled in the app, or over for so long that the app has let go of it.
                return finish(run.id, DictationResult(heard: "", text: "", mode: mode, seconds: seconds))
            }
            return finishWithWordsShown(run)
        }

        if let beat, run.launch == nil || beat.launch == run.launch {
            if run.launch != nil { (levels, seconds) = (beat.levels, beat.seconds) }
        } else if run.launch != nil {
            return finishWithWordsShown(run)
        }
        if run.launch == nil, LinkClock.age(of: run.since) > parts.timing.answerWithin {
            return give(up: run, .needsApp)
        }
        if let stoppedAt = run.stoppedAt, LinkClock.age(of: stoppedAt) > parts.timing.finishWithin {
            finishWithWordsShown(run)
        }
    }

    /// The app's last sign of life, if it is recent enough to count.
    private var beat: Beat? {
        parts.folder.read(Beat.self, from: .appPulse)
            .flatMap { LinkClock.age(of: $0.at) < parts.timing.deadAfter ? $0 : nil }
    }

    /// Picks up a dictation that began in the app for whichever keyboard comes first. One that a
    /// keyboard started or showed belongs to a field that only that keyboard knows.
    private func follow(_ beat: Beat?) {
        guard waiting == nil, let dictation = note?.dictation else { return }
        let isOver = dictation.end.map { LinkClock.age(of: $0.at) >= parts.timing.resultFresh } ?? false
        if isOver || asked.contains(where: { $0.settles(dictation.id) }) {
            // Nobody can use the words any more. The app cannot forget them while iOS has it stopped.
            if beat == nil {
                parts.folder.remove(.app)
                note = nil
            }
            return
        }
        let isPrivate = dictation.purpose.isPrivate
        guard dictation.purpose.isHandoff, !isTaken(dictation.id), !isPrivate || parts.isFieldPrivate() else { return }
        if let end = dictation.end {
            begin(dictation.id, mode: dictation.mode)
            run?.isPrivate = isPrivate
            show(dictation)
            finish(dictation.id, end.result(mode: dictation.mode), at: end.at)
        } else if let beat, beat.launch == note?.launch {
            begin(dictation.id, mode: dictation.mode)
            run?.isPrivate = isPrivate
            run?.launch = beat.launch
            show(dictation)
        }
    }

    /// The words of a dictation whose keyboard iOS ended before it had them. Never for a field on
    /// their own: only that keyboard knew which one. Private words are not offered at all.
    var unclaimed: LeftWords? {
        guard run == nil, waiting == nil, let dictation = note?.dictation, dictation.purpose.isForKeyboard,
              !dictation.purpose.isPrivate,
              let end = dictation.end, !end.heard.isEmpty, LinkClock.age(of: end.at) < parts.timing.resultFresh,
              !asked.contains(where: { $0.settles(dictation.id) }) else { return nil }
        return LeftWords(id: dictation.id, text: end.text.isEmpty ? end.heard : end.text, at: end.at) { [weak self] in
            self?.take(dictation.id)
        }
    }

    /// The words are here. An app that is gone cannot delete them itself, and one that iOS has just
    /// stopped still looks alive.
    private func take(_ id: UUID) {
        ask(.took, id)
        look()
        Task { [weak self, time = parts.timing.deadAfter] in
            try? await Task.sleep(for: .seconds(time * 1.1))
            self?.look()
        }
    }

    private func begin(_ id: UUID, mode: String) {
        run = Run(id: id)
        self.mode = mode
        (words, levels, seconds) = (HeardWords(), [], 0)
        ticking = Task { [weak self, pace = parts.timing.beat] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(pace))
                guard !Task.isCancelled, let self else { return }
                self.look()
            }
        }
    }

    private func claim() {
        guard let run, !run.isOurs else { return }
        self.run?.isOurs = true
        pulse.run(every: parts.timing.restingBeat)
        ask(.show, run.id)
    }

    /// Whether some keyboard showed it, stopped it or has its words.
    private func isTaken(_ id: UUID) -> Bool {
        asked.contains { $0.settles(id) || $0.dictation == id && ($0.ask == .show || $0.ask == .stop) }
    }

    private func close() {
        // The file is the other keyboard's if this one only followed.
        if run?.isOurs == true { pulse.stop() }
        run = nil
        ticking?.cancel()
        ticking = nil
    }

    private func show(_ dictation: SharedDictation) {
        if run?.stoppedAt == nil {
            switch dictation.stage {
            case .starting: phase = .starting
            case .listening: phase = .listening
            case .finishing, .ended: phase = .finishing
            }
        }
        guard dictation.words != words else { return }
        words = dictation.words
        onWords?(words.text)
    }

    /// The app wrote no text for these. The keyboard does it.
    private func finishWithWordsShown(_ run: Run) {
        finish(run.id, DictationResult(
            heard: words.text, text: "", mode: mode, seconds: seconds, problem: .interrupted))
    }

    private func give(up run: Run, _ problem: ListeningProblem) {
        // In case the app is only late.
        ask(.cancel, run.id)
        finish(run.id, DictationResult(heard: "", text: "", mode: mode, seconds: 0, problem: problem))
    }

    private func finish(_ id: UUID, _ result: DictationResult, at time: Double = LinkClock.now) {
        let (isOurs, isPrivate) = (run?.isOurs == true, run?.isPrivate == true)
        close()
        phase = result.heard.isEmpty ? result.problem.map(DictationSession.Phase.failed) ?? .idle : .idle
        waiting = Waiting(id: id, result: result, isOurs: isOurs, isPrivate: isPrivate, at: time)
        deliverWaiting()
    }

    private func deliverWaiting() {
        guard let onFinish, let waiting else { return }
        self.waiting = nil
        // A keyboard that iOS keeps behind this one may follow the same dictation, and come back
        // when the words are old.
        guard waiting.isOurs || !isTaken(waiting.id) && LinkClock.age(of: waiting.at) < parts.timing.resultFresh
        else { return }
        // Still in the shared file, for the field they were spoken for.
        guard waiting.isOurs || !waiting.isPrivate || parts.isFieldPrivate() else { return }
        onFinish(waiting.result)
        // Only now: whoever got the words has saved them. What the app no longer shows stays in its
        // History, because these may not be all the words.
        if note?.dictation?.id == waiting.id { take(waiting.id) }
    }

    private var asked: [KeyboardRequest] {
        parts.folder.read(KeyboardNote.self, from: .keyboard)?.requests ?? []
    }

    /// False when the keyboard may not write, which is what it is without Full Access.
    @discardableResult
    private func ask(_ ask: KeyboardRequest.Ask, _ id: UUID) -> Bool {
        let now = LinkClock.now
        var requests = asked
        // Above every earlier number, even when the file with those is gone.
        let number = max((requests.last?.number ?? 0) + 1, Int(now * 1000))
        requests.append(KeyboardRequest(number: number, dictation: id, ask: ask, at: now))
        do {
            try parts.folder.write(
                KeyboardNote(requests: requests.suffix(KeyboardNote.kept)), to: .keyboard)
        } catch { return false }
        parts.signals.post(.keyboardWrote)
        return true
    }
}

extension SharedDictation.End {
    func result(mode: String) -> DictationResult {
        DictationResult(heard: heard, text: text, mode: mode, seconds: seconds, problem: problem?.problem)
    }
}
