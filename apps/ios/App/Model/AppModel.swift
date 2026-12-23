import OnsetText
import SwiftUI

enum Place: Hashable { case history, notes, modes, vocabulary, dictate }

enum SettingsPage: Hashable { case all, keyboard, microphone, speech, about, licenses, compare, starts }

/// What the whole app shares: the data, the dictation, and where the user is.
@Observable
final class AppModel {
    let settings: AppSettings
    let library: Library
    let talk: AppTalk
    let speech: SpeechLanguage

    /// Nothing once setup is done.
    private(set) var setup: SetupProgress?
    private(set) var toast: Toast?
    var settingsPath: [SettingsPage] = []
    /// The note that is open.
    var notesPath: [UUID] = [] {
        didSet { for id in oldValue where !notesPath.contains(id) { tidy(id) } }
    }
    /// What the sheet of History and the one of Vocabulary show.
    var fixing: FixDraft?
    var editing: WordDraft?
    /// What was typed in a sheet that had to make room for a page.
    @ObservationIgnored private var unfinished: (fix: FixDraft?, word: WordDraft?)
    /// What a problem kept from happening, in words for an alert.
    private(set) var failure: String?
    var hasFailure: Bool {
        get { failure != nil }
        set { if !newValue { failure = nil } }
    }

    /// How long Undo stays. VoiceOver users get longer.
    @ObservationIgnored var undoSeconds = Tokens.Seconds.undo

    /// The app’s microphone for the page that compares keyboards. Nothing while somebody dictates.
    @ObservationIgnored var soundForMeasuring: () -> (any AudioSource)? = { nil }

    private var tab = Place.history
    @ObservationIgnored private var toastEnd: Task<Void, Never>?

    @ObservationIgnored private let microphone: SetupProgress.Microphone

    init(
        settings: AppSettings, library: Library, talk: AppTalk.Parts, speech: SpeechLanguage.Service,
        microphone: SetupProgress.Microphone = .init()
    ) {
        (self.settings, self.library, self.microphone) = (settings, library, microphone)
        self.talk = AppTalk(talk, library: library, settings: settings)
        self.speech = SpeechLanguage(speech, settings: settings)
        if !settings.finishedSetup { setup = SetupProgress(settings: settings, microphone: microphone) }
        self.talk.onNote = { [weak self] in self?.goToNewNote($0) }
    }

    /// The selected tab. Dictate is a tab only for the tab bar: choosing it starts a note, which opens
    /// when it ends, or goes on with the open one.
    var place: Place {
        get { talk.isOpen ? .dictate : tab }
        set {
            guard newValue == .dictate else { return tab = newValue }
            if tab == .notes, let open = notesPath.last.flatMap({ library.notes[$0] }) {
                dictate(in: open)
            } else {
                dictate(into: NotePiece())
            }
        }
    }

    /// The app came to the front.
    func activate() async {
        settings.refresh()
        setup?.refresh()
        await library.refresh(keepDays: settings.keepDays)
        await library.notes.load()
        // An empty note is left when iOS ended the app while it was open.
        for note in library.notes.all where note.isBlank && !notesPath.contains(note.id) { tidy(note.id) }
    }

    /// Tries something out, to the clipboard and History. On the screen of a dictation: the same
    /// kind again.
    func dictate() {
        dismissToast()
        if talk.isOpen { talk.again() } else { talk.start() }
    }

    /// Adds to a note, at the cursor or at its end.
    func dictate(in note: Note, at cursor: Int? = nil) { dictate(into: NotePiece(in: note, at: cursor)) }

    private func dictate(into piece: NotePiece) {
        dismissToast()
        talk.start(piece)
    }

    func cancelDictation() {
        guard let cancelled = talk.cancel() else { return }
        show(Toast(kind: .cancelled) { [weak self] in
            Task { await self?.talk.restore(cancelled) }
        })
    }

    func delete(_ dictation: Dictation) {
        guard attempt("Couldn’t delete the dictation.", { try library.delete(dictation) }) else { return }
        show(Toast(kind: .dictationDeleted) { [weak self] in
            self?.attempt("Couldn’t bring the dictation back.") { try self?.library.save(dictation) }
        })
    }

    func delete(_ term: Term) {
        guard attempt("Couldn’t delete the word.", { try library.delete(term) }) else { return }
        show(Toast(kind: .wordDeleted) { [weak self] in
            self?.attempt("Couldn’t bring the word back.") { try self?.library.save(term) }
        })
    }

    // MARK: Notes

    /// From outside the app. The list is behind it, whatever was open.
    func newNote() {
        closeSheets()
        (tab, notesPath) = (.notes, [])
        dictate(into: NotePiece())
    }

    /// An empty note, to type or to talk into.
    func writeNote() {
        let note = Note(text: "")
        guard attempt("Couldn’t make a note.", { try library.notes.save(note) }) else { return }
        dismissToast()
        (tab, notesPath) = (.notes, [note.id])
    }

    /// From a dictation right into the note it made.
    private func goToNewNote(_ id: UUID) {
        talk.close()
        // It is there when the screen in front has faded out, and does not come in from the side.
        var atOnce = Transaction()
        atOnce.disablesAnimations = true
        withTransaction(atOnce) { (tab, notesPath) = (.notes, [id]) }
        offerOtherWords()
    }

    /// Between the clean text of a new note and the words as they were spoken.
    private func offerOtherWords() {
        guard let outcome = talk.outcome, outcome.isCopied || outcome.wasInterrupted else { return }
        let kind: Toast.Kind = outcome.showsOriginal ? .noteAsSpoken : outcome.wasInterrupted ? .noteInterrupted : .noteCopied
        guard outcome.dictation.heard != outcome.dictation.text else { return show(Toast(kind: kind)) }
        show(Toast(kind: kind) { [weak self] in
            self?.talk.toggleOriginal()
            self?.offerOtherWords()
        })
    }

    func write(_ text: String, in note: Note) {
        if toast?.isAboutNewNote == true { dismissToast() }
        var note = note
        note.text = text
        attempt("Couldn’t save the note.") { try library.notes.save(note) }
    }

    func delete(_ note: Note) {
        guard attempt("Couldn’t delete the note.", { try library.notes.delete(note.id) }) else { return }
        notesPath.removeAll { $0 == note.id }
        guard !note.isBlank else { return }
        show(Toast(kind: .noteDeleted) { [weak self] in
            self?.attempt("Couldn’t bring the note back.") { try self?.library.notes.save(note) }
        })
    }

    /// A note without a word is not kept once the user leaves it.
    private func tidy(_ id: UUID) {
        if library.notes[id]?.isBlank == true { try? library.notes.delete(id) }
    }

    /// Runs what may fail, and says so when it does.
    @discardableResult
    func attempt(_ message: String, _ work: () throws -> Void) -> Bool {
        do { try work() } catch {
            failure = message
            return false
        }
        return true
    }

    // MARK: Sheets

    /// Opens the sheet with what was typed there before, if a page closed it.
    func fixWord(in dictation: Dictation) {
        if let fix = unfinished.fix, fix.id == dictation.id {
            (fixing, unfinished.fix) = (fix, nil)
        } else {
            fixing = FixDraft(dictation)
        }
    }

    /// The same for a word, or for a new one.
    func editWord(_ term: Term? = nil) {
        if let word = unfinished.word, term.map({ $0.id == word.id }) ?? word.isNew {
            (editing, unfinished.word) = (word, nil)
        } else {
            editing = term.map(WordDraft.init) ?? WordDraft()
        }
    }

    // MARK: Setup

    func openSetup(at step: SetupStep) { setup = SetupProgress(settings: settings, only: step, microphone: microphone) }

    /// One step may have been opened in the middle of setup, which then goes on where it was.
    func closeSetup() {
        setup = settings.finishedSetup ? nil : SetupProgress(settings: settings, microphone: microphone)
        // The keyboard saved what the user dictated on the last step.
        Task { await library.refresh(keepDays: settings.keepDays) }
    }

    // MARK: From outside

    /// A link brought the user here, perhaps from the keyboard to what it needs.
    func open(_ url: URL) {
        closeSheets()
        switch Destination(url) {
        case .microphone: openSetup(at: .microphone)
        case .language: openSetup(at: .speech)
        case .dictation, .privateDictation, .settings, nil: break
        }
    }

    /// Shows a dictation that was started from outside the app.
    func showDictation() {
        closeSheets()
        talk.show()
    }

    /// A sheet that was left open would cover the page.
    private func closeSheets() {
        if fixing != nil { unfinished.fix = fixing }
        if editing != nil { unfinished.word = editing }
        (fixing, editing) = (nil, nil)
    }

    // MARK: Toast

    func show(_ toast: Toast) {
        let seconds = undoSeconds
        toastEnd?.cancel()
        self.toast = toast
        toastEnd = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            if !Task.isCancelled { self?.toast = nil }
        }
    }

    func dismissToast() {
        toastEnd?.cancel()
        toast = nil
    }
}
