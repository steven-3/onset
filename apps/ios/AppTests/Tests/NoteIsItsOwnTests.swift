import Foundation
import Testing
@testable import Onset

/// A note gets the words of its own dictation and of no other, whoever else uses the microphone. The
/// app's real listener, session and link, with a made-up voice.
@MainActor @Suite(.serialized)
struct NoteIsItsOwnTests {
    let world = LinkWorld()
    let settings: AppSettings
    let library: Library
    let listener: Listener
    let model: AppModel
    var talk: AppTalk { model.talk }
    var notes: Notes { library.notes }

    init() {
        let world = world
        settings = AppSettings(UserDefaults(suiteName: "onset-test-\(UUID().uuidString)")!)
        (settings.finishedSetup, settings.mode) = (true, "clean")
        library = Library(
            history: world.history, vocabulary: Vocabulary(file: world.root.appending(path: "vocabulary.json")),
            notes: Notes(folder: world.root.appending(path: "Notes")), drafts: Drafts(folder: world.folder))
        listener = world.launchApp()
        model = AppModel(
            settings: settings, library: library,
            talk: .init(
                listener: listener,
                clean: { heard, mode in
                    try? await Task.sleep(for: .milliseconds(60))
                    return "\(mode):\(heard)"
                },
                copy: { world.clipboard = $0; return true }),
            speech: .init(supported: { [] }, isInstalled: { _ in false }, install: { _, _ in }),
            microphone: .init(access: { .allowed }, ask: {}))
    }

    private var texts: [String] { notes.all.map(\.text) }

    private func onDisk() async -> [String] {
        let next = Notes(folder: notes.folder)
        await next.load()
        return next.all.map(\.text)
    }

    /// Dictate in the tab bar. Its result stays on the screen.
    private func newNote(_ words: String) async {
        model.place = .dictate
        await world.says(words, in: listener)
        talk.stop()
        await until("the note is done") { !listener.isActive }
    }

    /// The Action Button, or the control in Control Center.
    private func pressShortcut(_ words: String) async {
        async let toggled = listener.toggle(mode: "clean")
        await world.says(words, in: listener)
        #expect(await toggled == .listening)
    }

    enum End: CaseIterable { case pressedAgain, stopInTheIsland, cancelInTheIsland, aCall }

    @Test(arguments: End.allCases) func theShortcutLeavesAFinishedNoteAlone(_ end: End) async {
        await newNote("buy milk and lemons")
        #expect(texts == ["clean:buy milk and lemons"])
        await pressShortcut("on my way")
        switch end {
        case .pressedAgain: #expect(await listener.toggle(mode: "clean") == .stopped)
        case .stopInTheIsland: await listener.finish()
        case .cancelInTheIsland: listener.cancel()
        case .aCall: world.microphone.breaks(.interrupted)
        }
        await until("over") { !listener.isActive }
        #expect(texts == ["clean:buy milk and lemons"])
        #expect(await onDisk() == texts)
        #expect(world.clipboard == (end == .cancelInTheIsland ? "clean:buy milk and lemons" : "clean:on my way"))
        #expect(world.history.all().map(\.heard) == (end == .cancelInTheIsland ? [] : ["on my way"]))
    }

    @Test(arguments: ["", "um"]) func aShortcutThatHeardNothingDeletesNoNote(_ said: String) async {
        await newNote("buy milk and lemons")
        world.recognizer.final = ""
        if said.isEmpty {
            async let toggled = listener.toggle(mode: "clean")
            await until("listening") {
                if world.microphone.isOpen { world.microphone.say() }
                return listener.phase == .listening
            }
            _ = await toggled
        } else {
            await pressShortcut(said)
        }
        await listener.finish()
        #expect(texts == ["clean:buy milk and lemons"])
        #expect(await onDisk() == texts)
        #expect(talk.outcome?.shown == "clean:buy milk and lemons", "the screen has nothing new to show")
    }

    /// The first press ever: iOS has not let Onset use the microphone in the background yet.
    @Test(arguments: [ListeningProblem.microphoneDenied, .failed("561015905")])
    func aShortcutThatMayNotListenDeletesNoNote(_ problem: ListeningProblem) async {
        world.stay = nil
        await newNote("buy milk and lemons")
        (world.microphone.openingFails, world.recognizer.final) = (problem, "")
        #expect(await listener.toggle(mode: "clean") == .needsApp)
        #expect(texts == ["clean:buy milk and lemons"])
        #expect(await onDisk() == texts)
    }

    /// Then the app comes to the front and starts the dictation on its own screen.
    @Test func theScreenOfAFailedTryMakesRoomForTheNextOne() async {
        world.microphone.openingFails = .microphoneDenied
        listener.start(.app, mode: "clean")
        model.showDictation()
        await until("it says why") { talk.problem == .microphoneDenied }
        world.microphone.openingFails = nil
        listener.start(.app, mode: "clean")
        model.showDictation()
        #expect(talk.problem == nil && talk.isOpen)
        await world.says("on my way", in: listener)
        talk.stop()
        await until("done") { talk.outcome?.shown == "clean:on my way" }
    }

    @Test func theScreenOfTheNoteShowsTheShortcutsWordsAndGoesOnWithThem() async {
        await newNote("buy milk and lemons")
        await pressShortcut("on my way")
        await listener.finish()
        #expect(talk.outcome?.shown == "clean:on my way" && talk.outcome?.note == nil)
        // Whatever is done with them there, the note is not theirs.
        talk.toggleOriginal()
        #expect(world.clipboard == "on my way")
        talk.choose(mode: "prompt")
        await until("written again") { talk.outcome?.shown == "prompt:on my way" }
        #expect(texts == ["clean:buy milk and lemons"])
        model.dictate()
        await world.says("one more", in: listener)
        talk.stop()
        await until("done") { !listener.isActive }
        #expect(texts == ["clean:buy milk and lemons"])
    }

    @Test func aNoteThatIsBeingWrittenAgainIsNotTheShortcuts() async {
        await newNote("buy milk and lemons")
        await pressShortcut("on my way")
        talk.choose(mode: "prompt")
        await listener.finish()
        try? await Task.sleep(for: .milliseconds(150))
        #expect(texts.count == 1 && texts[0].hasSuffix("buy milk and lemons"))
        #expect(talk.outcome?.dictation.heard == "on my way")
    }

    @Test func dictateWhileTheShortcutListensShowsThatAndLeavesTheNoteAlone() async {
        await newNote("buy milk and lemons")
        await pressShortcut("on my way")
        model.dictate()
        #expect(talk.outcome == nil && talk.isOpen, "the screen shows what runs, with Stop")
        try? await Task.sleep(for: .milliseconds(300))
        talk.stop()
        await until("done") { !listener.isActive }
        #expect(texts == ["clean:buy milk and lemons"] && talk.outcome?.shown == "clean:on my way")
    }

    @Test func twoNotesAreTwoNotes() async {
        await newNote("one")
        model.dictate()
        await world.says("two", in: listener)
        talk.stop()
        await until("done") { !listener.isActive }
        talk.choose(mode: "casual")
        await until("written again") { talk.outcome?.shown == "casual:two" }
        #expect(Set(texts) == ["clean:one", "casual:two"])
        await pressShortcut("three")
        await listener.finish()
        #expect(Set(texts) == ["clean:one", "casual:two"])
    }

    @Test func theShortcutLeavesTheOpenNoteAlone() async throws {
        let note = Note(text: "Shopping")
        try notes.save(note)
        (model.place, model.notesPath) = (.notes, [note.id])
        await newNote("lemons")
        #expect(texts == ["Shopping\nclean:lemons"])
        await pressShortcut("on my way")
        await listener.finish()
        #expect(texts == ["Shopping\nclean:lemons"] && !talk.isOpen)
    }

    /// In another app the user takes a note's words over into the keyboard and cancels there. Onset is
    /// behind and draws nothing, so its screen still waits.
    @Test func whatTheKeyboardDictatesAfterACancelledNoteStaysOutOfIt() async {
        model.place = .dictate
        await world.says("buy milk", in: listener)
        await until("saved") { texts == ["buy milk"] }
        listener.start(.handoff, mode: "clean")
        let keyboard = world.keyboard()
        await until("the keyboard has it") {
            keyboard.look()
            return keyboard.words.text == "buy milk"
        }
        keyboard.cancel()
        await until("cancelled") { !listener.isActive && keyboard.isAvailable }
        #expect(texts == ["buy milk"], "nobody cancelled the note in Onset")

        var got: String?
        keyboard.onFinish = { got = $0.text }
        keyboard.start(mode: "clean")
        await world.says("a word for the chat", in: keyboard)
        // Longer than Onset takes to save the words of a note.
        try? await Task.sleep(for: .milliseconds(400))
        keyboard.stop()
        await until("done") { got == "clean:a word for the chat" }
        #expect(texts == ["buy milk"])
        #expect(await onDisk() == texts)
        #expect(world.history.all().isEmpty)
    }

    @Test func afterTheKeyboardTookANotesWordsDictateIsAnotherNote() async {
        model.place = .dictate
        await world.says("see you", in: listener)
        listener.start(.handoff, mode: "clean")
        await listener.finish()
        #expect(texts == ["clean:see you"] && talk.outcome?.note == notes.all.first?.id)
        model.dictate()
        await world.says("later", in: listener)
        talk.stop()
        await until("done") { !listener.isActive }
        #expect(Set(texts) == ["clean:see you", "clean:later"])
    }

    /// The words for a password or a card number are for the keyboard alone.
    @Test func privateWordsNeverReachTheScreensOfTheApp() async {
        await newNote("buy milk and lemons")
        let shown = talk.outcome
        listener.start(.privateHandoff, mode: "raw")
        await world.says("4111 1111", in: listener)
        // The shortcut for a new note comes in the middle of it.
        model.newNote()
        model.showDictation()
        #expect(talk.outcome == shown, "the screen of the note is as it was")
        await listener.finish()
        talk.choose(mode: "clean")
        try? await Task.sleep(for: .milliseconds(150))
        #expect(texts == ["clean:buy milk and lemons"] && world.history.all().isEmpty)
        #expect(world.clipboard == "clean:buy milk and lemons")
        #expect(talk.outcome?.dictation.heard == "buy milk and lemons")
    }

    @Test func privateWordsStayOutOfTheNoteThatIsBeingSpoken() async {
        model.place = .dictate
        await world.says("buy milk", in: listener)
        listener.start(.privateHandoff, mode: "raw")
        await until("the private one listens") { listener.purpose == .privateHandoff }
        #expect(texts == ["clean:buy milk"], "the note has all its words")
        await world.says("4111 1111", in: listener)
        try? await Task.sleep(for: .milliseconds(400))
        await listener.finish()
        #expect(texts == ["clean:buy milk"] && talk.outcome?.shown == "clean:buy milk")
    }

    // MARK: A note that is changed or deleted meanwhile

    @Test func aNoteDeletedWhileItsNewWordsAreCleanedDoesNotComeBack() async throws {
        let note = Note(text: "Old plans")
        try notes.save(note)
        (model.place, model.notesPath) = (.notes, [note.id])
        model.place = .dictate
        await world.says("lemons", in: listener)
        world.recognizer.finishHangs = true
        talk.stop()
        #expect(texts == ["Old plans\nlemons"] && listener.isActive)
        model.delete(note)
        await until("done") { !listener.isActive }
        // What was just said is in a note of its own. What was deleted stays deleted.
        #expect(texts == ["clean:lemons"])
        #expect(await onDisk() == texts)
    }

    @Test func aNoteDeletedWhileCancelledWordsAreBroughtBackStaysDeleted() async throws {
        let note = Note(text: "Old plans")
        try notes.save(note)
        (model.place, model.notesPath) = (.notes, [note.id])
        model.place = .dictate
        await world.says("lemons", in: listener)
        model.cancelDictation()
        #expect(texts == ["Old plans"])
        try #require(model.toast).takeBack()
        try? await Task.sleep(for: .milliseconds(10))
        model.delete(note)
        await until("back") { texts == ["clean:lemons"] }
    }

    @Test func wordsTypedIntoANoteMeanwhileStay() async throws {
        let note = Note(text: "Shopping")
        try notes.save(note)
        (model.place, model.notesPath) = (.notes, [note.id])
        model.place = .dictate
        await world.says("lemons", in: listener)
        await until("saved") { texts == ["Shopping\nlemons"] }
        // A correction of the keyboard that came late.
        model.write("Shopping list\nlemons", in: notes.all[0])
        talk.stop()
        await until("done") { !listener.isActive }
        #expect(texts.count == 1 && texts[0].hasPrefix("Shopping list\n") && texts[0].hasSuffix("clean:lemons"))
    }

    /// Restore was tapped, and the Action Button came first.
    @Test(arguments: [true, false]) func cancelledWordsComeBackWhileAnotherDictationRuns(isNote: Bool) async throws {
        if isNote { model.place = .dictate } else { model.dictate() }
        await world.says("not lost", in: listener)
        model.cancelDictation()
        let toast = try #require(model.toast)
        await pressShortcut("on my way")
        toast.takeBack()
        let kept = { isNote ? texts : world.history.all().map(\.text) }
        await until("kept") { kept() == ["clean:not lost"] }
        #expect(listener.isActive && !talk.isOpen)
        await listener.finish()
        #expect(world.clipboard == "clean:on my way")
        #expect(kept().contains("clean:not lost") && texts.count == (isNote ? 1 : 0))
    }

    @Test func withHistoryOffCancelledWordsOutliveTheClipboard() async throws {
        world.savesHistory = false
        model.settings.saveHistory = false
        model.dictate()
        await world.says("not lost", in: listener)
        model.cancelDictation()
        let toast = try #require(model.toast)
        await pressShortcut("on my way")
        toast.takeBack()
        await until("kept") { listener.rescued.map(\.result.text) == ["clean:not lost"] }
        await listener.finish()
        #expect(world.clipboard == "clean:on my way" && world.history.all().isEmpty)
        #expect(listener.rescued.map(\.result.text) == ["clean:not lost"])
    }

    /// A screen that was left open on a problem.
    @Test func anothersWordsAreNotOnThisScreen() async {
        model.dictate()
        await world.says("mine", in: listener)
        #expect(talk.words.text == "mine")
        await listener.finish()
        await pressShortcut("the shortcut's")
        #expect(talk.words.text.isEmpty)
        await listener.finish()
    }
}
