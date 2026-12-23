import Foundation
import Observation

/// Dictating in the app: from the tap on Dictate to the text on the clipboard, and in Notes.
@Observable
final class AppTalk {
    /// The end of a dictation, as the result screen shows it.
    struct Outcome: Equatable {
        var dictation: Dictation
        var isCopied: Bool
        /// A call or an alarm ended the dictation.
        var wasInterrupted = false
        var showsOriginal = false
        /// The new note that has the words. Nothing: they are in History, if that is on.
        var note: UUID?
        /// The note could not be written, so the words went to History and the clipboard alone.
        var isNoteLost = false
        /// The words go on changing in their note while they are on screen.
        fileprivate var place: NoteInProgress?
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
        fileprivate var place: NoteInProgress?
    }

    private struct Mine {
        let id: UUID
        /// Where in Notes the words go. Nothing: to History.
        var place: NoteInProgress?
    }

    private(set) var isOpen = false
    private(set) var added: Added?
    private(set) var outcome: Outcome?
    /// The end as this screen shows it. Words that became a note are shown there, while this fades out.
    var result: Outcome? { outcome?.note == nil ? outcome : nil }
    private(set) var problem: ListeningProblem?
    private(set) var session: any Dictating
    /// A dictation on this screen became a note. Whoever listens goes there, and closes the screen.
    @ObservationIgnored var onNote: (UUID) -> Void = { _ in }

    @ObservationIgnored private let parts: Parts
    @ObservationIgnored private let library: Library
    @ObservationIgnored private let settings: AppSettings
    /// The dictation this screen waits for. The session may run others.
    @ObservationIgnored private var mine: Mine?
    /// The dictation this screen shows or showed last.
    @ObservationIgnored private var shown: UUID?
    /// Where the next words go when the user dictates again on the screen of the last ones.
    @ObservationIgnored private var next: NotePiece?
    @ObservationIgnored private var watch: Task<Void, Never>?
    @ObservationIgnored private var rewriting: Task<Void, Never>?

    init(_ parts: Parts, library: Library, settings: AppSettings) {
        (self.parts, self.library, self.settings, session) = (parts, library, settings, parts.session)
        session.onFinish = { [weak self] in self?.finished($0) }
    }

    /// Into `piece` of a note, or to the clipboard and History.
    func start(_ piece: NotePiece? = nil) {
        guard !session.isActive else { return show() }
        if piece == nil { session.start(mode: settings.mode) } else { session.startNote(mode: settings.mode) }
        guard let id = parts.running() else { return }
        wait(for: Mine(id: id, place: piece.map(NoteInProgress.init)), next: piece)
        keepWatch(id)
    }

    /// Dictate on the screen of the last dictation: the same again.
    func again() { start(next) }

    /// Shows a dictation that was started from outside the app.
    func show() {
        guard session.isActive, let id = parts.running() else { return }
        if id == mine?.id { isOpen = true } else { wait(for: Mine(id: id), next: nil) }
    }

    private func wait(for dictation: Mine, next: NotePiece?) {
        watch?.cancel()
        rewriting?.cancel()
        (isOpen, outcome, problem) = (true, nil, nil)
        (mine, self.next, shown) = (dictation, next, dictation.id)
    }

    /// The live words of this screen's dictation. The session's may be another's by now, and a card
    /// number meant for another app has no place here.
    var words: HeardWords {
        let words = session.words
        return parts.running() == shown ? words : HeardWords()
    }

    /// The dictation of this screen is the one that runs.
    private var isMine: Bool { session.isActive && mine != nil && parts.running() == mine?.id }

    /// The dictation on screen was cancelled from outside the app: in the Island or in the keyboard.
    var isOver: Bool {
        isOpen && outcome == nil && problem == nil && (session.phase == .idle || parts.running() != mine?.id)
    }

    func stop() {
        watch?.cancel()
        saveWords()
        session.stop()
    }

    /// Returns the words so far, for whoever offers to bring them back.
    @discardableResult
    func cancel() -> Cancelled? {
        guard isMine, var place = mine.map(\.place) else {
            close()
            return nil
        }
        watch?.cancel()
        let seconds = session.seconds
        let heard = session.cancel()
        place?.takeBack(from: library.notes)
        close()
        return heard.isEmpty ? nil : Cancelled(
            dictation: dictation(heard: heard, text: "", seconds: seconds), place: place)
    }

    /// Brings back a cancelled dictation, as if it had been stopped. While another one runs, the screen
    /// is that one's.
    func restore(_ cancelled: Cancelled) async {
        var dictation = cancelled.dictation
        dictation.text = await written(dictation.heard)
        guard !session.isActive else {
            let kept = keep(dictation, in: cancelled.place)
            // Nothing has them but the clipboard, and the one that runs takes that when it ends.
            if let kept, kept.note == nil, !settings.saveHistory { parts.offer(dictation) }
            return
        }
        (isOpen, problem) = (true, nil)
        deliver(dictation, to: cancelled.place)
    }

    func close() {
        rewriting?.cancel()
        // One that still runs brings its words to where they belong, without the screen.
        if !isMine { mine = nil }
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
            guard !Task.isCancelled, let now = self.outcome, now.dictation.id == dictation.id else { return }
            dictation.mode = settings.mode
            deliver(dictation, to: now.place)
        }
    }

    /// Swaps the clean text for the words as spoken, and back, also in the note they became. The
    /// clipboard follows, so what the user sees is what a paste brings.
    func toggleOriginal() {
        guard var changed = outcome else { return }
        changed.showsOriginal.toggle()
        let shown = changed.shown
        changed.isCopied = parts.copy(shown)
        _ = changed.place?.write(shown, to: library.notes)
        outcome = changed
    }

    func copyAgain() {
        guard let outcome else { return }
        self.outcome?.isCopied = parts.copy(outcome.shown)
    }

    private func finished(_ result: DictationResult) {
        guard let ended = parts.ended() else { return }
        guard let mine, mine.id == ended.id else { return othersFinished(result, ended) }
        self.mine = nil
        watch?.cancel()
        var place = mine.place
        guard !result.text.isEmpty else {
            place?.takeBack(from: library.notes)
            problem = result.problem ?? .silent
            return
        }
        let dictation = dictation(of: result, ended)
        guard ended.isKept else {
            return deliver(dictation, to: place, wasInterrupted: result.problem == .interrupted)
        }
        // The keyboard asked for the words of a note while they came. Both have them.
        if place?.write(dictation.text, to: library.notes) == false { place = nil }
        show(dictation, wasInterrupted: result.problem == .interrupted, in: place)
    }

    /// The Action Button or the keyboard dictated. Whatever was said before is not touched.
    private func othersFinished(_ result: DictationResult, _ ended: Ended) {
        if !ended.isKept, !result.text.isEmpty { _ = keep(dictation(of: result, ended), in: nil) }
        // The keyboard's is meant for another app. The Action Button's is the user's next dictation in
        // Onset, so a screen with an earlier one goes on with it.
        guard isOpen, !ended.isForKeyboard, !result.text.isEmpty else {
            Task { await library.refresh(keepDays: settings.keepDays) }
            return
        }
        (mine, next, problem) = (nil, nil, nil)
        show(dictation(of: result, ended), wasInterrupted: result.problem == .interrupted, in: nil)
    }

    /// Words that the session has saved and copied.
    private func show(_ dictation: Dictation, wasInterrupted: Bool, in place: NoteInProgress?) {
        outcome = Outcome(
            dictation: dictation, isCopied: dictation.delivered, wasInterrupted: wasInterrupted,
            note: place?.piece.note.id, place: place)
        Task { await library.refresh(keepDays: settings.keepDays) }
        goToNote()
    }

    private func deliver(_ dictation: Dictation, to place: NoteInProgress?, wasInterrupted: Bool = false) {
        guard var outcome = keep(dictation, in: place) else { return close() }
        outcome.wasInterrupted = wasInterrupted
        next = place?.piece
        self.outcome = outcome
        goToNote()
    }

    private func goToNote() {
        if isOpen, let note = outcome?.note { onNote(note) }
    }

    /// Saves first, so the words survive whatever the clipboard does. Nothing to show for words that
    /// were added to a note: its page shows them.
    private func keep(_ dictation: Dictation, in place: NoteInProgress?) -> Outcome? {
        var (dictation, place) = (dictation, place)
        if place?.write(dictation.text, to: library.notes) == true, let piece = place?.piece {
            guard piece.isNew else {
                added = Added(note: piece.note.id, text: dictation.text, end: piece.end(of: dictation.text))
                return nil
            }
            dictation.delivered = parts.copy(dictation.text)
            return Outcome(
                dictation: dictation, isCopied: dictation.delivered, note: piece.note.id, place: place)
        }
        if settings.saveHistory { try? library.save(dictation) }
        dictation.delivered = parts.copy(dictation.text)
        if settings.saveHistory { try? library.save(dictation) }
        return Outcome(dictation: dictation, isCopied: dictation.delivered, isNoteLost: place != nil)
    }

    /// The words so far, as spoken. iOS may end the app at any moment.
    private func saveWords() {
        guard isMine else { return }
        let words = session.words.text
        if !words.isEmpty { _ = mine?.place?.write(words, to: library.notes) }
    }

    private func dictation(of result: DictationResult, _ ended: Ended) -> Dictation {
        var dictation = dictation(heard: result.heard, text: result.text, seconds: result.seconds)
        if ended.isKept { (dictation.id, dictation.delivered) = (ended.id, ended.delivered) }
        return dictation
    }

    private func dictation(heard: String, text: String, seconds: Double) -> Dictation {
        Dictation(heard: heard, text: text, mode: settings.mode, seconds: seconds, origin: .app, delivered: false)
    }

    /// Never empty: a sentence of nothing but fillers stays as spoken.
    private func written(_ heard: String) async -> String {
        let text = await parts.clean(heard, settings.mode)
        return text.isEmpty ? heard : text
    }

    private func keepWatch(_ id: UUID) {
        watch = Task {
            var patience = Patience()
            while true {
                try? await Task.sleep(for: parts.tick)
                guard !Task.isCancelled, mine?.id == id, isMine else { return }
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
