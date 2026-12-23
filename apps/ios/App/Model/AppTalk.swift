import Foundation
import Observation

/// Dictating in the app: from the tap on Dictate to the text on the clipboard, and in Notes.
@Observable
final class AppTalk {
    struct Parts {
        var session: any Dictating
        var clean: (_ heard: String, _ mode: String) async -> String
        /// Puts text on the clipboard. False when it did not get there.
        var copy: (String) -> Bool
        /// For a session that saves and copies the words itself before `onFinish`: what became of them.
        var kept: (() -> Kept?)?
        /// How often the open microphone is looked at.
        var tick: Duration = .milliseconds(250)
    }

    struct Kept {
        let id: UUID
        /// The text got to the clipboard, or to the keyboard.
        let delivered: Bool
        let isForKeyboard: Bool
    }

    /// The end of a dictation, as the result screen shows it.
    struct Outcome: Equatable {
        var dictation: Dictation
        var isCopied: Bool
        /// A call or an alarm ended the dictation.
        var wasInterrupted = false
        var showsOriginal = false
        /// The note that has the words. Nothing: they are in History, if that is on.
        var note: UUID?
        /// The note could not be written, so the words went to History and the clipboard alone.
        var isNoteLost = false
        var shown: String { showsOriginal ? dictation.heard : dictation.text }
    }

    /// Words that a note got, for the page that shows it.
    struct Added: Equatable {
        let note: UUID
        let text: String
        /// Where they end, counted in characters.
        let end: Int
        /// The same words twice are two times.
        private let time = UUID()
    }

    /// The words of a cancelled dictation, and where they were going.
    struct Cancelled {
        var dictation: Dictation
        fileprivate var piece: NotePiece?
    }

    private(set) var isOpen = false
    private(set) var added: Added?
    private(set) var outcome: Outcome?
    private(set) var problem: ListeningProblem?
    private(set) var session: any Dictating

    @ObservationIgnored private let parts: Parts
    @ObservationIgnored private let library: Library
    @ObservationIgnored private let settings: AppSettings
    /// Where in Notes the words go. Nothing: to History.
    @ObservationIgnored private var piece: NotePiece?
    /// The words the note has by now.
    @ObservationIgnored private var saved = ""
    @ObservationIgnored private var watch: Task<Void, Never>?
    @ObservationIgnored private var rewriting: Task<Void, Never>?

    init(_ parts: Parts, library: Library, settings: AppSettings) {
        (self.parts, self.library, self.settings, session) = (parts, library, settings, parts.session)
        session.onFinish = { [weak self] in self?.finished($0) }
    }

    /// Into `piece` of a note, or to the clipboard and History.
    func start(_ piece: NotePiece? = nil) {
        guard !session.isActive else { return show() }
        rewriting?.cancel()
        (isOpen, outcome, problem) = (true, nil, nil)
        (self.piece, saved) = (piece, "")
        if piece == nil { session.start(mode: settings.mode) } else { session.startNote(mode: settings.mode) }
        keepWatch()
    }

    /// Dictate on the screen of the last dictation: the same again. After a note that is another.
    func again() { start(outcome?.note == nil ? piece : NotePiece()) }

    /// Shows a dictation that was started from outside the app.
    func show() {
        guard session.isActive, !isOpen else { return }
        (isOpen, outcome, problem, piece) = (true, nil, nil, nil)
    }

    /// The dictation on screen was cancelled from outside the app: in the Island or in the keyboard.
    var isOver: Bool { isOpen && session.phase == .idle && outcome == nil && problem == nil }

    func stop() {
        watch?.cancel()
        saveWords()
        session.stop()
    }

    /// Returns the words so far, for whoever offers to bring them back.
    @discardableResult
    func cancel() -> Cancelled? {
        watch?.cancel()
        let (seconds, piece) = (session.seconds, piece)
        let heard = session.cancel()
        takeBack()
        close()
        return heard.isEmpty ? nil : Cancelled(
            dictation: dictation(heard: heard, text: "", seconds: seconds), piece: piece)
    }

    /// Brings back a cancelled dictation, as if it had been stopped.
    func restore(_ cancelled: Cancelled) async {
        guard !session.isActive else { return }
        var dictation = cancelled.dictation
        dictation.text = await written(dictation.heard)
        guard !session.isActive else { return }
        (isOpen, problem, piece) = (true, nil, cancelled.piece.map(upToDate))
        deliver(dictation)
    }

    /// The user may have changed or deleted the note since.
    private func upToDate(_ piece: NotePiece) -> NotePiece {
        guard !piece.isNew, let note = library.notes[piece.note.id] else { return NotePiece() }
        return note == piece.note ? piece : NotePiece(in: note)
    }

    func close() {
        rewriting?.cancel()
        piece = nil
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
        if let piece { try? library.notes.save(piece.note(saying: next.shown)) }
    }

    func copyAgain() {
        guard let outcome else { return }
        self.outcome?.isCopied = parts.copy(outcome.shown)
    }

    private func finished(_ result: DictationResult) {
        watch?.cancel()
        let isWaiting = isOpen && outcome == nil && problem == nil
        guard isWaiting || parts.kept?()?.isForKeyboard != true else {
            // The user dictated in another app. The screen keeps what it shows.
            Task { await library.refresh(keepDays: settings.keepDays) }
            return
        }
        guard !result.text.isEmpty else {
            takeBack()
            problem = result.problem ?? .silent
            return
        }
        var dictation = dictation(heard: result.heard, text: result.text, seconds: result.seconds)
        let wasInterrupted = result.problem == .interrupted
        guard let kept = parts.kept?() else { return deliver(dictation, wasInterrupted: wasInterrupted) }
        // The keyboard asked for the words of a note while they came. Both have them.
        if let piece { try? library.notes.save(piece.note(saying: dictation.text)) }
        (dictation.id, dictation.delivered) = (kept.id, kept.delivered)
        outcome = Outcome(dictation: dictation, isCopied: kept.delivered, wasInterrupted: wasInterrupted)
        Task { await library.refresh(keepDays: settings.keepDays) }
    }

    /// Saves first, so the words survive whatever the clipboard does.
    private func deliver(_ dictation: Dictation, wasInterrupted: Bool = false) {
        var dictation = dictation
        if let piece, (try? library.notes.save(piece.note(saying: dictation.text))) != nil {
            guard piece.isNew else {
                added = Added(note: piece.note.id, text: dictation.text, end: piece.end(of: dictation.text))
                return close()
            }
            dictation.delivered = parts.copy(dictation.text)
            outcome = Outcome(
                dictation: dictation, isCopied: dictation.delivered, wasInterrupted: wasInterrupted,
                note: piece.note.id)
            return
        }
        if settings.saveHistory { try? library.save(dictation) }
        dictation.delivered = parts.copy(dictation.text)
        if settings.saveHistory { try? library.save(dictation) }
        outcome = Outcome(
            dictation: dictation, isCopied: dictation.delivered, wasInterrupted: wasInterrupted,
            isNoteLost: piece != nil)
    }

    /// The words so far, as spoken. iOS may end the app at any moment.
    private func saveWords() {
        guard let piece, session.isActive else { return }
        let words = session.words.text
        guard !words.isEmpty, words != saved else { return }
        if (try? library.notes.save(piece.note(saying: words))) != nil { saved = words }
    }

    /// The note is again what it was before the dictation.
    private func takeBack() {
        guard let piece, !saved.isEmpty else { return }
        if piece.isNew { try? library.notes.delete(piece.note.id) } else { try? library.notes.save(piece.note) }
        saved = ""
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
                saveWords()
                switch patience.judge(words: session.words.text, at: session.seconds) {
                case .goOn: continue
                // Words may still be on their way. `finished` says so when there are none.
                case .finish, .nothingHeard: return session.stop()
                }
            }
        }
    }
}
