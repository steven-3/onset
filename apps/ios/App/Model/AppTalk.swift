import Foundation
import Observation

/// Dictating in the app: from the tap on Dictate to the text on the clipboard.
@Observable
final class AppTalk {
    struct Parts {
        var session: any Dictating
        var clean: (_ heard: String, _ mode: String) async -> String
        /// Puts text on the clipboard. False when it did not get there.
        var copy: (String) -> Bool
        /// For a session that saves and copies the words itself before `onFinish`: which dictation it
        /// saved, and whether the text got to the clipboard.
        var kept: (() -> (id: UUID, delivered: Bool)?)?
        /// How often the open microphone is looked at.
        var tick: Duration = .milliseconds(250)
    }

    /// The end of a dictation, as the result screen shows it.
    struct Outcome: Equatable {
        var dictation: Dictation
        var isCopied: Bool
        /// A call or an alarm ended the dictation.
        var wasInterrupted = false
        var showsOriginal = false
        var shown: String { showsOriginal ? dictation.heard : dictation.text }
    }

    private(set) var isOpen = false
    private(set) var outcome: Outcome?
    private(set) var problem: ListeningProblem?
    private(set) var session: any Dictating

    @ObservationIgnored private let parts: Parts
    @ObservationIgnored private let library: Library
    @ObservationIgnored private let settings: AppSettings
    @ObservationIgnored private var watch: Task<Void, Never>?
    @ObservationIgnored private var rewriting: Task<Void, Never>?

    init(_ parts: Parts, library: Library, settings: AppSettings) {
        (self.parts, self.library, self.settings, session) = (parts, library, settings, parts.session)
        session.onFinish = { [weak self] in self?.finished($0) }
    }

    func start() {
        guard !session.isActive else { return show() }
        rewriting?.cancel()
        (isOpen, outcome, problem) = (true, nil, nil)
        session.start(mode: settings.mode)
        keepWatch()
    }

    /// Shows a dictation that was started from outside the app.
    func show() {
        guard session.isActive, !isOpen else { return }
        (isOpen, outcome, problem) = (true, nil, nil)
    }

    /// The dictation on screen was cancelled from outside the app: in the Island or in the keyboard.
    var isOver: Bool { isOpen && session.phase == .idle && outcome == nil && problem == nil }

    func stop() {
        watch?.cancel()
        session.stop()
    }

    /// Returns the words so far, for whoever offers to bring them back.
    @discardableResult
    func cancel() -> Dictation? {
        watch?.cancel()
        let seconds = session.seconds
        let heard = session.cancel()
        close()
        return heard.isEmpty ? nil : dictation(heard: heard, text: "", seconds: seconds)
    }

    /// Brings back a cancelled dictation, as if it had been stopped.
    func restore(_ cancelled: Dictation) async {
        guard !session.isActive else { return }
        var dictation = cancelled
        dictation.text = await written(cancelled.heard)
        guard !session.isActive else { return }
        (isOpen, problem) = (true, nil)
        deliver(dictation)
    }

    func close() {
        rewriting?.cancel()
        session.dismiss()
        // The words stay for the screen to fade out with. The next dictation clears them.
        isOpen = false
    }

    /// Changes how the words are written. While listening it counts for the whole dictation, and
    /// afterwards the text on screen is written again.
    func choose(mode: String) {
        settings.mode = mode
        session.change(mode: mode)
        guard isOpen, let outcome else { return }
        rewriting?.cancel()
        rewriting = Task {
            var dictation = outcome.dictation
            dictation.text = await written(dictation.heard)
            guard !Task.isCancelled, self.outcome?.dictation.id == dictation.id else { return }
            dictation.mode = settings.mode
            deliver(dictation)
        }
    }

    /// Swaps the clean text for the words as spoken, and back. The clipboard follows, so what the
    /// user sees is what a paste brings.
    func toggleOriginal() {
        guard var next = outcome else { return }
        next.showsOriginal.toggle()
        next.isCopied = parts.copy(next.shown)
        outcome = next
    }

    func copyAgain() {
        guard let outcome else { return }
        self.outcome?.isCopied = parts.copy(outcome.shown)
    }

    private func finished(_ result: DictationResult) {
        watch?.cancel()
        guard !result.text.isEmpty else {
            problem = result.problem ?? .silent
            return
        }
        var dictation = dictation(heard: result.heard, text: result.text, seconds: result.seconds)
        let wasInterrupted = result.problem == .interrupted
        guard let kept = parts.kept?() else { return deliver(dictation, wasInterrupted: wasInterrupted) }
        (dictation.id, dictation.delivered) = kept
        outcome = Outcome(dictation: dictation, isCopied: kept.delivered, wasInterrupted: wasInterrupted)
        Task { await library.refresh(keepDays: settings.keepDays) }
    }

    /// Saves first, so the words survive whatever the clipboard does.
    private func deliver(_ dictation: Dictation, wasInterrupted: Bool = false) {
        var dictation = dictation
        if settings.saveHistory { try? library.save(dictation) }
        dictation.delivered = parts.copy(dictation.text)
        if settings.saveHistory { try? library.save(dictation) }
        outcome = Outcome(
            dictation: dictation, isCopied: dictation.delivered, wasInterrupted: wasInterrupted)
    }

    private func dictation(heard: String, text: String, seconds: Double) -> Dictation {
        Dictation(heard: heard, text: text, mode: settings.mode, seconds: seconds, origin: .app, delivered: false)
    }

    /// Never empty: a sentence of nothing but fillers stays as spoken.
    private func written(_ heard: String) async -> String {
        let text = await parts.clean(heard, settings.mode)
        return text.isEmpty ? heard : text
    }

    private func keepWatch() {
        watch?.cancel()
        watch = Task {
            var patience = Patience()
            while session.isActive {
                try? await Task.sleep(for: parts.tick)
                guard !Task.isCancelled else { return }
                switch patience.judge(words: session.words.text, at: session.seconds) {
                case .goOn: continue
                case .finish: return session.stop()
                case .nothingHeard:
                    session.cancel()
                    problem = .silent
                    return
                }
            }
        }
    }
}
