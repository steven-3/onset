import Foundation
import Observation

/// Everything the app listens to goes through here: its own Dictate button, the keyboard, the
/// handoff and the Action Button share one microphone and one session. It decides where the words
/// go, keeps them, and closes the microphone when nobody needs it.
@Observable
final class Listener {
    private(set) var purpose: DictationPurpose?
    private(set) var outcome: Outcome?
    /// The one that runs, unless no screen but the handoff's may show it.
    var dictation: UUID? { purpose?.isPrivate == false ? run?.id : nil }
    /// With History off: words that iOS cut short by ending the app, or that still waited for the keyboard
    /// when another dictation began, until the user has seen them.
    private(set) var rescued: [Outcome] = [] {
        didSet { keeper.offer(rescued) }
    }
    /// While the words of an earlier app process are looked after.
    @ObservationIgnored private(set) var rescue: Task<Void, Never>?
    /// While the microphone is kept open for the keyboard: until when.
    private(set) var readyUntil: Date?

    @ObservationIgnored var onWords: ((String) -> Void)?
    /// After the text is kept and copied. A note does both itself.
    @ObservationIgnored var onFinish: ((DictationResult) -> Void)?
    /// A dictation from outside the app began or ended.
    @ObservationIgnored var onRunningChange: (() -> Void)?

    @ObservationIgnored private let parts: Parts
    private let session: DictationSession
    @ObservationIgnored private let microphone: ReadyMicrophone
    @ObservationIgnored private let link: AppLink
    @ObservationIgnored private let feed: GlanceFeed
    @ObservationIgnored private let keeper: WordKeeper
    @ObservationIgnored private var run: Run?
    /// Starts once the last words of the one that runs are where they belong.
    @ObservationIgnored private var next: (purpose: DictationPurpose, mode: String)?
    @ObservationIgnored private var ticking: Task<Void, Never>?
    @ObservationIgnored private var awake: (() -> Void)?
    @ObservationIgnored private var readyAfterwards = ReadyAfterwards.asChosen

    private enum ReadyAfterwards {
        case asChosen
        case until(Date?)
    }

    private struct Run {
        var shared: SharedDictation
        var began = LinkClock.now
        /// When the words last changed.
        var spokeAt = LinkClock.now
        var openedAt: Date?
        var hadKeyboard = false
        /// Somebody waits to hear whether the microphone opens, and deals with it if not.
        var isTrial = false
        var id: UUID { shared.id }
    }

    init(_ parts: Parts) {
        self.parts = parts
        let microphone = ReadyMicrophone(tail: parts.limits.tail, parts.speech.source)
        self.microphone = microphone
        var speech = parts.speech
        speech.source = { microphone.forOneDictation() }
        session = DictationSession(speech)
        link = AppLink(folder: parts.folder, signals: parts.signals, timing: parts.timing)
        feed = GlanceFeed(parts.glance)
        keeper = WordKeeper(
            folder: parts.folder, history: parts.history, savesHistory: parts.savesHistory, copyText: parts.copy)

        microphone.stay = { [weak self] in self?.stayTime }
        microphone.onChange = { [weak self] in self?.readyChanged() }
        session.onWords = { [weak self] in self?.onWords?($0) }
        session.onFinish = { [weak self] in self?.finished($0) }
        link.onRequest = { [weak self] in self?.answer($0) }
        rescueWords()
    }

    // MARK: Starting and stopping

    /// Starts a dictation. One that already runs goes on, and its words go to the keyboard if that
    /// is what is asked for now. Private words never share a dictation with others: then it ends, and
    /// the new one follows.
    func start(_ purpose: DictationPurpose, mode: String, id: UUID = UUID()) {
        guard let run else { return begin(purpose, mode: mode, id: id) }
        guard purpose.isForKeyboard else { return }
        if purpose.isPrivate == run.shared.purpose.isPrivate {
            next = nil
            redirect(to: purpose)
        } else {
            next = (purpose, mode)
            stop()
        }
    }

    /// Hears what the keyboard said while iOS had the app stopped. Call it when the app is back.
    func look() { link.look() }

    enum Toggled { case listening, stopped, needsApp }

    /// The Action Button, the control or a shortcut: starts without showing the app, or stops and
    /// copies. `needsApp`: iOS did not let the microphone open, and nothing is left running.
    func toggle(mode: String) async -> Toggled {
        if run != nil {
            await finish()
            return .stopped
        }
        let glance = Glance(stage: .starting, since: .now)
        // First the Live Activity, then the microphone: iOS ends a background recording without one.
        guard feed.isAllowed, (try? feed.begin(glance)) != nil else { return .needsApp }
        begin(.shortcut, mode: mode, id: UUID())
        run?.isTrial = true
        guard let id = run?.id else { return .needsApp }

        while run?.id == id, session.phase != .listening, let began = run?.began,
              LinkClock.age(of: began) < parts.limits.opening {
            try? await Task.sleep(for: .milliseconds(20))
        }
        guard run?.id == id else { return session.isActive ? .listening : await withdraw() }
        guard session.phase == .listening else {
            cancel()
            return .needsApp
        }
        run?.isTrial = false
        return .listening
    }

    /// Stops, and returns once the words are where they belong.
    func finish() async {
        guard let id = run?.id else { return }
        stop()
        while run?.id == id { try? await Task.sleep(for: .milliseconds(20)) }
    }

    func stopStayingReady() { microphone.stopStayingReady() }

    /// "Stay ready" was changed in Settings. Counts at once for a microphone that is merely ready,
    /// and never opens one.
    func readyTimeChanged() { microphone.change(to: parts.stayReady()) }

    /// Opens the microphone for the keyboard ahead of a dictation. Only in the foreground.
    func stayReady() async throws {
        guard run == nil, let time = parts.stayReady() else { return }
        try await microphone.stayReady(for: time)
    }

    /// The microphone for the page that measures keyboards. Nothing while somebody dictates.
    func soundForMeasuring() -> (any AudioSource)? { run == nil && !session.isActive ? microphone.forOneDictation() : nil }

    private func begin(_ purpose: DictationPurpose, mode: String, id: UUID) {
        keepUnclaimed()
        let shared = SharedDictation(id: id, mode: mode, purpose: purpose)
        run = Run(shared: shared)
        next = nil
        // Private words that waited for the keyboard make room.
        fallAsleep()
        // The Action Button leaves the ready time as it found it.
        readyAfterwards = purpose == .shortcut ? .until(microphone.readyUntil) : .asChosen
        self.purpose = purpose
        outcome = nil
        if purpose != .shortcut { dropGlance() }
        session.start(mode: mode)
        link.show(shared)
        link.be(.busy)
        ticking = Task { [weak self, pace = parts.timing.beat] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(pace))
                guard !Task.isCancelled, let self else { return }
                self.tick()
            }
        }
        onRunningChange?()
    }

    private func redirect(to purpose: DictationPurpose) {
        run?.shared.purpose = purpose
        readyAfterwards = .asChosen
        self.purpose = purpose
        dropGlance()
    }

    // MARK: While it runs

    private func tick() {
        guard var run else { return }
        switch session.phase {
        case .starting: run.shared.stage = .starting
        case .listening: run.shared.stage = .listening
        case .idle, .finishing, .failed:
            run.shared.stage = .finishing
            stayAwake()
        }
        if run.shared.words != session.words {
            (run.shared.settled, run.shared.open) = (session.words.settled, session.words.open)
            run.spokeAt = LinkClock.now
        }
        if run.openedAt == nil, session.phase == .listening {
            (run.openedAt, run.spokeAt) = (.now, LinkClock.now)
        }
        let isAlone = keyboardLeft(&run)
        self.run = run
        // Private words are in no file before there is a keyboard that shows them.
        link.show(run.shared.purpose.isPrivate && !link.hasKeyboard ? run.shared.withoutWords : run.shared)
        link.show(levels: session.levels, seconds: session.seconds)
        // Only the Action Button's words are for the Lock Screen.
        if run.shared.purpose == .shortcut { feed.update(glance(of: run)) }
        if session.phase == .listening, isAlone || isQuiet(run) { stop() }
    }

    private func isQuiet(_ run: Run) -> Bool {
        let limits = parts.limits
        let limit = !session.words.text.isEmpty ? limits.silence
            : run.shared.purpose.isForKeyboard ? limits.noWordInHandoff : limits.noWord
        return LinkClock.age(of: run.spokeAt) > limit
    }

    /// Whether the keyboard that followed this dictation is gone, killed or put away. One that has
    /// not come back from the handoff yet is still expected.
    private func keyboardLeft(_ run: inout Run) -> Bool {
        guard run.shared.purpose.isForKeyboard else { return false }
        if link.hasKeyboard {
            run.hadKeyboard = true
            return false
        }
        return run.hadKeyboard || (run.shared.purpose == .keyboard
            && LinkClock.age(of: run.began) > parts.timing.keyboardGoneAfter)
    }

    private func glance(of run: Run) -> Glance {
        let stage: Glance.Stage = switch run.shared.stage {
        case _ where run.openedAt == nil: .starting
        case .starting: .starting
        case .listening: .listening
        case .finishing, .ended: .finishing
        }
        return Glance(stage: stage, words: Glance.tail(of: run.shared.words.text), since: run.openedAt ?? .now)
    }

    // MARK: The end

    private func finished(_ result: DictationResult) {
        guard let run else { return }
        close()
        // Nothing but "um" was said. The clipboard keeps what it has.
        let hasText = !result.text.isEmpty
        let isPrivate = run.shared.purpose.isPrivate
        // Awake until private words are gone: iOS may never let a stopped app delete them.
        if isPrivate, hasText { stayAwake() }
        defer { if !isPrivate || !hasText { fallAsleep() } }
        var outcome = Outcome(id: run.id, purpose: run.shared.purpose, result: result, delivered: false)
        if hasText { keeper.keep(outcome) }

        if run.shared.purpose.isForKeyboard {
            hand(result, of: run)
        } else {
            link.show(nil)
            if run.shared.purpose == .note {
                outcome.delivered = true
            } else if hasText {
                outcome = keeper.copy(outcome)
            }
        }
        self.outcome = outcome
        presence()
        if feed.isShowing { conclude(outcome, isTrial: run.isTrial) }
        onFinish?(result)
        onRunningChange?()
        if let next { begin(next.purpose, mode: next.mode, id: UUID()) }
    }

    /// The words are not wanted. Returns them, for whoever offers to restore them.
    @discardableResult
    func cancel() -> String {
        let words = session.cancel()
        next = nil
        guard run != nil else { return words }
        close()
        defer { fallAsleep() }
        link.show(nil)
        presence()
        dropGlance()
        onRunningChange?()
        return words
    }

    /// The closed microphone no longer keeps the app running, and the last words are still to come.
    private func stayAwake() {
        guard awake == nil else { return }
        awake = parts.stayAwake { [weak self] in
            if let self, let outcome, outcome.purpose.isPrivate { drop(outcome.id) }
        }
    }

    private func fallAsleep() {
        awake?()
        awake = nil
    }

    private func close() {
        run = nil
        purpose = nil
        ticking?.cancel()
        ticking = nil
    }

    private func hand(_ result: DictationResult, of run: Run) {
        var shared = run.shared
        shared.stage = .ended
        (shared.settled, shared.open) = (result.heard, "")
        shared.end = .init(
            heard: result.heard, text: result.text, seconds: result.seconds,
            problem: result.problem.map(SharedProblem.init), at: LinkClock.now)
        link.show(shared)
        letGo(of: shared.id, in: parts.timing.resultFresh)
    }

    /// Private words that the keyboard has, or that nobody came for in time.
    private func drop(_ id: UUID) {
        if link.shown?.id == id { link.show(nil) }
        guard let last = outcome, last.id == id, last.purpose.isPrivate, !last.result.heard.isEmpty else { return }
        outcome = nil
        if run == nil { fallAsleep() }
    }

    /// Words that no keyboard came for do not stay in the shared folder.
    private func letGo(of id: UUID, in seconds: Double) {
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            self?.drop(id)
        }
    }

    private func conclude(_ outcome: Outcome, isTrial: Bool) {
        let result = outcome.result
        let stage: Glance.Stage
        if !result.text.isEmpty {
            stage = outcome.delivered ? .copied : .copyFailed
        } else {
            switch result.problem {
            case nil, .silent, .interrupted: stage = .nothingHeard
            default: stage = .failed
            }
        }
        // Whoever tried shows the app instead.
        if isTrial, result.problem != nil, stage == .failed { return }
        feed.update(Glance(stage: stage, since: .now))
        // Nobody else keeps the app awake now that the microphone is closed.
        let end = endGlance(after: stage == .copyFailed ? parts.limits.done * 5 : parts.limits.done)
        guard stage == .copyFailed else { return }
        Task { [weak self] in
            await end.value
            self?.dropUncopied()
        }
    }

    private func dropGlance() {
        if feed.isShowing { endGlance(after: .zero) }
    }

    @discardableResult
    private func endGlance(after time: Duration) -> Task<Void, Never> {
        let rest = parts.stayAwake {}
        let end = feed.end(after: time)
        Task {
            await end.value
            rest()
        }
        return end
    }

    private func withdraw() async -> Toggled {
        // It ended by itself, or was cancelled, while it was opening.
        guard case .failed(let problem) = session.phase, problem != .silent else { return .stopped }
        session.dismiss()
        await feed.end(after: .zero).value
        return .needsApp
    }

    // MARK: Keeping the words

    /// Tries again what iOS refused in the background. Returns whether there was anything to copy.
    @discardableResult
    func copyAgain() -> Bool {
        guard run == nil, let last = keeper.uncopied else { return false }
        outcome = keeper.copy(last)
        dropGlance()
        return true
    }

    /// Only the Live Activity leads to text that waits to be copied. Once that is gone, with time
    /// for a tap that is on its way, the text goes too.
    private func dropUncopied() {
        guard let last = keeper.uncopied else { return }
        Task { [keeper, time = parts.timing.resultFresh] in
            try? await Task.sleep(for: .seconds(time))
            if keeper.uncopied?.id == last.id { keeper.dropUncopied() }
        }
    }

    /// Words an earlier app process had when iOS ended it.
    private func rescueWords() {
        dropUncopied()
        link.taken.forEach(keeper.forget)
        rescued = keeper.rescued.filter { !link.isSettled($0.id) }
        // Private words end with the process that heard them.
        guard let left = link.leftover, !left.purpose.isPrivate else { return link.show(nil) }
        if let end = left.end {
            // In History already, and it may still wait for the keyboard.
            let rest = parts.timing.resultFresh - LinkClock.age(of: end.at)
            guard rest > 0 else { return link.show(nil) }
            link.show(left)
            return letGo(of: left.id, in: rest)
        }
        let heard = left.words.text
        // A note was saved as it was spoken.
        guard !heard.isEmpty, left.purpose != .note else { return link.show(nil) }
        // Later the user may be in another chat.
        let isForKeyboard = left.purpose.isForKeyboard && link.leftoverAge < parts.timing.resultFresh
        func keep(_ text: String) -> DictationResult {
            let result = DictationResult(
                heard: heard, text: text, mode: left.mode, seconds: 0, problem: .interrupted)
            let outcome = Outcome(id: left.id, purpose: left.purpose, result: result, delivered: false)
            if parts.savesHistory() { keeper.keep(outcome) } else { offer(outcome) }
            return result
        }
        // As spoken for now: iOS may end the app again at any moment.
        _ = keep(heard)
        rescue = Task {
            let text = await parts.speech.clean(heard, left.mode)
            // The keyboard may have come for them meanwhile. `answer` deletes them.
            guard !link.taken.contains(left.id) else { return }
            let result = keep(text)
            // Another dictation may have run, and its words may wait for the keyboard.
            guard link.shown?.id == left.id else { return }
            if isForKeyboard { hand(result, of: Run(shared: left)) } else { link.show(nil) }
        }
    }

    /// Finished words that no keyboard came for yet make room for the next dictation. With History on
    /// they are in there.
    private func keepUnclaimed() {
        guard let last = link.shown, let end = last.end, !end.text.isEmpty, !last.purpose.isPrivate,
              !link.isSettled(last.id), !parts.savesHistory() else { return }
        offer(Outcome(id: last.id, purpose: last.purpose, result: end.result(mode: last.mode), delivered: false))
    }

    /// Keeps words that are nowhere else until the user has seen them in Onset.
    func offer(_ outcome: Outcome) {
        rescued = rescued.filter { $0.id != outcome.id } + [outcome]
    }

    /// The user has read these rescued words, or copied them. More may have come since.
    func dropRescued(_ seen: [UUID]) { rescued.removeAll { seen.contains($0.id) } }

    // MARK: The keyboard

    private func answer(_ request: KeyboardRequest) {
        let isCurrent = run?.id == request.dictation
        switch request.ask {
        case .start(let mode):
            if run == nil { begin(.keyboard, mode: mode, id: request.dictation) }
        case .show: break
        case .stop:
            if isCurrent { stop() }
        case .cancel:
            if isCurrent { cancel() } else if outcome?.purpose.isPrivate == true { drop(request.dictation) }
        case .took:
            if isCurrent { cancel() }
            // The keyboard keeps its own copy, and knows whether the text reached the field.
            keeper.forget(request.dictation)
            rescued.removeAll { $0.id == request.dictation }
            if outcome?.id == request.dictation { outcome?.delivered = true }
            drop(request.dictation)
            if run == nil { link.show(nil) }
        }
    }

    // MARK: Staying ready

    private var stayTime: Duration? {
        switch readyAfterwards {
        case .asChosen: parts.stayReady()
        case .until(let date):
            // Unless Settings say less by now.
            parts.stayReady().flatMap { time in date.map { min(time, .seconds($0.timeIntervalSinceNow)) } }
        }
    }

    private func readyChanged() {
        readyUntil = microphone.readyUntil
        presence()
    }

    private func presence() {
        link.be(run != nil ? .busy : microphone.isReady ? .ready : .gone)
    }
}

// The app's own dictating screen takes the listener as the dictation it shows.
extension Listener: Dictating {
    var phase: DictationSession.Phase { session.phase }
    var words: HeardWords { session.words }
    var levels: [Float] { session.levels }
    var seconds: Double { session.seconds }
    var isActive: Bool { session.isActive }

    func start(mode: String) { start(.app, mode: mode) }
    func startNote(mode: String) { start(.note, mode: mode) }
    func change(mode: String) {
        run?.shared.mode = mode
        session.change(mode: mode)
    }
    func stop() {
        if run != nil { stayAwake() }
        session.stop()
    }
    func dismiss() { session.dismiss() }
}
