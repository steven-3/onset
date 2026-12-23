import Foundation

/// The app's end of the link: shows the keyboard the dictation the app runs, and hears what the
/// keyboard asks for.
final class AppLink {
    /// A dictation an earlier app process was in the middle of, or had finished for a keyboard that
    /// did not take it yet.
    private(set) var leftover: SharedDictation?
    /// Seconds since that process last showed that it lives.
    let leftoverAge: Double
    var onRequest: ((KeyboardRequest) -> Void)?

    private let folder: LinkFolder
    private let signals: any Signals
    private let timing: LinkTiming
    private let pulse: Pulse
    private var note: AppNote
    private var hasWritten = false
    /// The last request acted on.
    private var answered: Int
    private var listening: AnyObject?

    init(folder: LinkFolder, signals: any Signals, timing: LinkTiming) {
        (self.folder, self.signals, self.timing) = (folder, signals, timing)
        let launch = UUID()
        pulse = Pulse(folder: folder, file: .appPulse, launch: launch)
        note = AppNote(launch: launch)
        leftoverAge = folder.read(Beat.self, from: .appPulse).map { LinkClock.age(of: $0.at) } ?? .infinity

        // Whatever was asked before this process began was meant for another one.
        answered = folder.read(KeyboardNote.self, from: .keyboard)?.requests.last?.number ?? 0
        if let last = folder.read(AppNote.self, from: .app) {
            note.revision = last.revision
            if let dictation = last.dictation, !isSettled(dictation.id) {
                leftover = dictation
                note.dictation = dictation
            }
        }
        listening = signals.listen(for: .keyboardWrote) { [weak self] in self?.look() }
    }

    /// Acts on everything the keyboard asked for since the last look.
    func look() {
        for request in requests where request.number > answered {
            answered = request.number
            if case .start = request.ask, LinkClock.age(of: request.at) > timing.answerWithin { continue }
            onRequest?(request)
        }
    }

    private var requests: [KeyboardRequest] { folder.read(KeyboardNote.self, from: .keyboard)?.requests ?? [] }

    /// Whether the keyboard has the words, or does not want them.
    func isSettled(_ id: UUID) -> Bool { requests.contains { $0.settles(id) } }

    /// The dictations whose words the keyboard has, also those it took while no app was there to hear it.
    var taken: [UUID] { requests.filter { $0.ask == .took }.map(\.dictation) }

    var shown: SharedDictation? { note.dictation }

    /// What the keyboard sees from now on. Writes only what changed.
    func show(_ dictation: SharedDictation?) {
        leftover = nil
        guard dictation != note.dictation || !hasWritten else { return }
        hasWritten = true
        note.dictation = dictation
        note.revision += 1
        try? folder.write(note, to: .app)
        pulse.say { $0.revision = note.revision }
        signals.post(.appWrote)
    }

    func show(levels: [Float], seconds: Double) {
        let short = levels.map { ($0 * 100).rounded() / 100 }
        pulse.say { ($0.levels, $0.seconds) = (short, seconds) }
    }

    enum Presence { case gone, ready, busy }

    /// Whether the keyboard can count on this app.
    func be(_ presence: Presence) {
        guard presence != .gone else { return pulse.stop() }
        pulse.say {
            $0.revision = note.revision
            $0.isReady = presence == .ready
            if presence == .ready { ($0.levels, $0.seconds) = ([], 0) }
        }
        pulse.run(every: presence == .busy ? timing.beat : timing.restingBeat)
        if presence == .ready { signals.post(.appWrote) }
    }

    /// A keyboard is on screen and follows this dictation.
    var hasKeyboard: Bool {
        guard let beat = folder.read(Beat.self, from: .keyboardPulse) else { return false }
        return LinkClock.age(of: beat.at) < timing.keyboardGoneAfter
    }
}

extension KeyboardRequest {
    /// Whether nobody needs that dictation's words after this.
    func settles(_ id: UUID) -> Bool { dictation == id && (ask == .took || ask == .cancel) }
}
