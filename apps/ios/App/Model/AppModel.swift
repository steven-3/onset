import Foundation
import Observation
import OnsetText

enum Place: Hashable { case history, modes, vocabulary, dictate }

enum SettingsPage: Hashable { case all, keyboard, microphone, speech, about, licences }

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
    }

    /// The selected tab. Dictate is a tab only for the tab bar: choosing it starts a dictation, and
    /// the tab before is still there when it ends.
    var place: Place {
        get { talk.isOpen ? .dictate : tab }
        set { if newValue == .dictate { dictate() } else { tab = newValue } }
    }

    /// The app came to the front.
    func activate() async {
        settings.refresh()
        setup?.refresh()
        await library.refresh(keepDays: settings.keepDays)
    }

    func dictate() {
        dismissToast()
        talk.start()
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
        case .dictation, .settings, nil: break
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
