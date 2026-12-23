import Foundation
import Testing
@testable import Onset

struct NotesTests {
    let scratch = Scratch()
    var notes: Notes { scratch.library.notes }

    /// The notes as the next start of the app finds them.
    private func reopened() async -> [Note] {
        let next = Notes(folder: notes.folder)
        await next.load()
        #expect(next.isLoaded)
        return next.all
    }

    @Test func notesAreThereAfterARestartNewestFirst() async throws {
        try notes.save(Note(created: Date(timeIntervalSinceNow: -60), text: "older"))
        try notes.save(Note(text: "newer"))
        #expect(notes.all.map(\.text) == ["newer", "older"])
        #expect(await reopened() == notes.all)
    }

    @Test func historyHasNoSayInNotes() async throws {
        scratch.settings.saveHistory = false
        try notes.save(Note(created: Date(timeIntervalSinceNow: -400 * 86_400), text: "last year"))
        await scratch.library.refresh(keepDays: 7)
        #expect(await reopened().map(\.text) == ["last year"])
        #expect(scratch.history.all().isEmpty)
    }

    @Test(arguments: ["{", "", #"{"version":2,"id":"5","body":[]}"#])
    func aFileThatCannotBeReadHidesNoOther(_ broken: String) async throws {
        try notes.save(Note(text: "good"))
        let file = notes.folder.appending(path: "broken.json")
        try Data(broken.utf8).write(to: file)
        #expect(await reopened().map(\.text) == ["good"])
        #expect(try Data(contentsOf: file) == Data(broken.utf8), "it is left as it is")
    }

    @Test func aFileSaysWhichVersionItIs() async throws {
        let note = Note(text: "one")
        try notes.save(note)
        let file = notes.folder.appending(path: "\(note.id.uuidString).json")
        let saved = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        #expect(saved["version"] as? Int == 1 && saved["text"] as? String == "one")
    }

    @Test func aDeletedNoteIsGoneAndUndoPutsItBackInItsPlace() async throws {
        let middle = Note(created: Date(timeIntervalSinceNow: -60), text: "middle")
        try notes.save(Note(text: "newest"))
        try notes.save(middle)
        try notes.save(Note(created: Date(timeIntervalSinceNow: -120), text: "oldest"))
        try notes.delete(middle.id)
        #expect(await reopened().map(\.text) == ["newest", "oldest"])
        try notes.save(middle)
        #expect(await reopened().map(\.text) == ["newest", "middle", "oldest"])
    }

    @Test func whatHappensWhileTheFolderIsReadCounts() async throws {
        for index in 0..<150 { try notes.save(Note(created: .distantPast, text: "row \(index)")) }
        // Often enough that the change falls between listing the folder and showing it.
        for (round, gone) in notes.all.prefix(20).enumerated() {
            let next = Notes(folder: notes.folder)
            let load = Task { await next.load() }
            for _ in 0..<(round % 6) { await Task.yield() }
            let new = Note(text: "new \(round)")
            try next.save(new)
            try next.delete(gone.id)
            await load.value
            #expect(next.all.first == new && !next.all.contains(gone))
            #expect(next.all.count == 150 - round)
            try next.delete(new.id)
        }
    }

    @Test func theTitleIsTheFirstLineWithWords() {
        let note = Note(text: "\n  Shopping \n\noat milk\nlemons")
        #expect(note.title == "Shopping" && note.rest == "oat milk lemons")
        #expect(Note(text: "one line").rest.isEmpty)
        #expect(!Note(text: " \n").title.isEmpty && Note(text: " \n").isBlank)
    }

    @Test func notesAreFoundAndGroupedByDay() {
        let now = Date()
        let all = [
            Note(created: now, text: "Meet at the café"),
            Note(created: now - 86_400 * 3, text: "Shopping\nlemons"),
        ]
        #expect(NoteDay.group(all, now: now).map(\.notes.count) == [1, 1])
        #expect(NoteDay.group(all, now: now).first?.title == "Today")
        #expect(NoteDay.group(all, matching: " cafe ", now: now).flatMap(\.notes) == [all[0]])
        #expect(NoteDay.group(all, matching: "LEMON", now: now).flatMap(\.notes) == [all[1]])
        #expect(NoteDay.group(all, matching: "kestrel", now: now).isEmpty)
    }
}

/// Where the words land in a note that has text already.
struct NotePieceTests {
    private func write(_ words: String, into text: String, at offset: Int?) -> String {
        NotePiece(in: Note(text: text), at: offset).note(saying: words).text
    }

    @Test func wordsAtTheEndGetALineOfTheirOwn() {
        #expect(write("Lemons.", into: "Oat milk.", at: nil) == "Oat milk.\nLemons.")
        #expect(write("Lemons.", into: "Oat milk.\n", at: nil) == "Oat milk.\nLemons.")
        #expect(write("Lemons.", into: "", at: nil) == "Lemons.")
    }

    @Test func wordsAtTheCursorKeepTheirDistance() {
        #expect(write("very", into: "a good day", at: 1) == "a very good day")
        #expect(write("very", into: "a good day", at: 2) == "a very good day")
        #expect(write("today", into: "Come, please", at: 4) == "Come today, please")
        #expect(write("two", into: "(one)", at: 1) == "(two one)")
        #expect(write("好", into: "你们", at: 1) == "你好们")
        #expect(write("Yes.", into: "no", at: 99) == "no Yes.")
    }

    @Test func theCursorGoesBehindTheWords() {
        let piece = NotePiece(in: Note(text: "a good day"), at: 1)
        #expect(piece.end(of: "very") == 6)
        #expect(NotePiece(in: Note(text: "👩‍👩‍👧 hi"), at: 1).note(saying: "and").text == "👩‍👩‍👧 and hi")
    }
}

/// Talking into notes.
struct NoteTalkTests {
    let scratch = Scratch()
    let session = FakeSession()
    let clipboard = Clipboard()
    let model: AppModel
    var talk: AppTalk { model.talk }
    var notes: Notes { scratch.library.notes }

    final class Clipboard { var text: String? }

    init() {
        let clipboard = clipboard
        scratch.settings.finishedSetup = true
        scratch.settings.mode = "clean"
        model = AppModel(
            settings: scratch.settings, library: scratch.library,
            talk: .init(
                session: session, clean: { heard, mode in "\(mode):\(heard)" },
                copy: { clipboard.text = $0; return true }, tick: .milliseconds(2)),
            speech: .init(supported: { [] }, isInstalled: { _ in false }, install: { _, _ in }),
            microphone: .init(access: { .allowed }, ask: {}))
    }

    private func end(_ heard: String, problem: ListeningProblem? = nil) {
        session.words = HeardWords(settled: heard)
        session.end(DictationResult(
            heard: heard, text: heard.isEmpty ? "" : "clean:\(heard)", mode: "clean", seconds: 3, problem: problem))
    }

    private func onDisk() async -> [String] {
        let next = Notes(folder: notes.folder)
        await next.load()
        return next.all.map(\.text)
    }

    @Test func dictateInTheAppMakesANoteAndCopiesIt() async {
        model.place = .dictate
        #expect(session.isNote && talk.isOpen)
        end("see you")
        #expect(notes.all.map(\.text) == ["clean:see you"])
        #expect(await onDisk() == ["clean:see you"])
        #expect(talk.outcome?.isCopied == true && clipboard.text == "clean:see you")
        #expect(talk.outcome?.note == notes.all.first?.id)
        #expect(scratch.history.all().isEmpty, "a dictation is kept in one place")
    }

    @Test func theWordsAreSavedWhileTheUserTalks() async {
        model.place = .dictate
        #expect(notes.all.isEmpty, "no empty note before the first word")
        session.words = HeardWords(settled: "remember the ", open: "long")
        #expect(await until { notes.all.map(\.text) == ["remember the long"] })
        session.words = HeardWords(settled: "remember the long cable")
        #expect(await until { notes.all.map(\.text) == ["remember the long cable"] })
        // What the next start finds if iOS ends the app now.
        #expect(await onDisk() == ["remember the long cable"])
    }

    @Test func theLastWordsAreSavedBeforeTheyAreCleaned() async {
        model.place = .dictate
        session.words = HeardWords(settled: "last words")
        talk.stop()
        #expect(await onDisk() == ["last words"])
    }

    @Test func historyOffStillKeepsNotes() async {
        scratch.settings.saveHistory = false
        model.place = .dictate
        end("keep me")
        #expect(await onDisk() == ["clean:keep me"])
    }

    @Test func aCallKeepsTheWordsInTheNote() {
        model.place = .dictate
        end("call me", problem: .interrupted)
        #expect(notes.all.map(\.text) == ["clean:call me"] && talk.outcome?.wasInterrupted == true)
    }

    @Test(arguments: ["", "um"])
    func nothingSaidLeavesNoNote(_ heard: String) async {
        model.place = .dictate
        session.words = HeardWords(open: heard)
        if !heard.isEmpty { #expect(await until { !notes.all.isEmpty }) }
        session.end(DictationResult(heard: heard, text: "", mode: "clean", seconds: 1))
        #expect(notes.all.isEmpty && talk.problem == .silent)
        // Dictate on the same screen tries again.
        model.dictate()
        end("now")
        #expect(notes.all.map(\.text) == ["clean:now"])
    }

    @Test func cancelTakesTheNoteBackAndRestoreBringsIt() async throws {
        model.place = .dictate
        session.words = HeardWords(settled: "not this")
        #expect(await until { !notes.all.isEmpty })
        model.cancelDictation()
        #expect(notes.all.isEmpty)
        #expect(await onDisk().isEmpty)
        try model.tapToast()
        #expect(await until { notes.all.map(\.text) == ["clean:not this"] })
        #expect(talk.outcome?.note != nil)
    }

    @Test func aModeThatIsChosenLaterLeavesTheNoteAlone() async {
        model.place = .dictate
        end("see you")
        talk.choose(mode: "prompt")
        try? await Task.sleep(for: .milliseconds(50))
        #expect(notes.all.map(\.text) == ["clean:see you"] && clipboard.text == "clean:see you")
    }

    @Test func dictateFromTheListIsAnotherNote() {
        model.place = .dictate
        end("one")
        model.notesPath = []
        model.place = .dictate
        end("two")
        #expect(Set(notes.all.map(\.text)) == ["clean:one", "clean:two"])
    }

    @Test func aDictationOpensTheNoteItMade() async throws {
        model.place = .history
        model.place = .dictate
        end("see you")
        let note = try #require(notes.all.first)
        #expect(!talk.isOpen && model.place == .notes && model.notesPath == [note.id])
        #expect(model.toast?.kind == .noteCopied)
        // Dictate goes on in it.
        model.place = .dictate
        end("soon")
        #expect(notes.all.map(\.text) == ["clean:see you\nclean:soon"] && model.notesPath == [note.id])
    }

    @Test func theWordsAsSpokenAreOneTapAwayInTheNewNote() throws {
        model.place = .dictate
        end("um see you")
        try model.tapToast()
        #expect(notes.all.map(\.text) == ["um see you"] && clipboard.text == "um see you")
        #expect(model.toast?.kind == .noteAsSpoken)
        try model.tapToast()
        #expect(notes.all.map(\.text) == ["clean:um see you"] && model.toast?.kind == .noteCopied)
        // What is typed is not taken back.
        model.write("see you at nine", in: notes.all[0])
        #expect(model.toast == nil && notes.all.map(\.text) == ["see you at nine"])
    }

    @Test func wordsThatNeededNoCleaningOfferNothing() {
        model.place = .dictate
        session.end(DictationResult(heard: "see you", text: "see you", mode: "clean", seconds: 1))
        #expect(model.toast?.kind == .noteCopied && model.toast?.takeBack == nil)
    }

    @Test func aNewNoteIsOpenAndEmpty() async throws {
        model.writeNote()
        let note = try #require(notes.all.first)
        #expect(model.place == .notes && model.notesPath == [note.id] && note.isBlank)
        #expect(NoteDay.group(notes.all).isEmpty, "the list has no row for it yet")
        model.write("Shopping", in: note)
        #expect(await onDisk() == ["Shopping"])
        model.place = .dictate
        end("lemons")
        #expect(notes.all.map(\.text) == ["Shopping\nclean:lemons"])
    }

    @Test func dictateFillsAnEmptyNewNote() {
        model.writeNote()
        model.place = .dictate
        end("lemons")
        #expect(notes.all.map(\.text) == ["clean:lemons"] && model.notesPath == notes.all.map(\.id))
    }

    @Test func aNewNoteWithoutAWordIsNotKept() async throws {
        model.writeNote()
        model.notesPath = []
        #expect(notes.all.isEmpty)

        model.writeNote()
        model.delete(try #require(notes.all.first))
        #expect(notes.all.isEmpty && model.toast == nil, "nothing to bring back")

        // iOS ended the app while one was open.
        try notes.save(Note(text: ""))
        await model.activate()
        #expect(await onDisk().isEmpty)
    }

    @Test func dictateInAnOpenNoteAddsToIt() async throws {
        clipboard.text = "mine"
        let note = Note(text: "Shopping")
        try notes.save(note)
        (model.place, model.notesPath) = (.notes, [note.id])
        model.place = .dictate
        session.words = HeardWords(settled: "lemons")
        #expect(await until { notes[note.id]?.text == "Shopping\nlemons" })
        end("lemons")
        #expect(notes.all.map(\.text) == ["Shopping\nclean:lemons"])
        // Back in the note at once, with the clipboard as it was.
        #expect(!talk.isOpen && talk.outcome == nil && model.place == .notes)
        #expect(talk.added?.note == note.id && clipboard.text == "mine")
    }

    @Test func wordsGoToTheCursor() throws {
        let note = Note(text: "a good day")
        try notes.save(note)
        model.dictate(in: note, at: 1)
        end("very")
        #expect(notes.all.map(\.text) == ["a clean:very good day"])
        #expect(talk.added?.end == "a clean:very".count)
    }

    @Test func cancelInANoteLeavesItAsItWas() async throws {
        let note = Note(text: "a good day")
        try notes.save(note)
        model.dictate(in: note, at: 1)
        session.words = HeardWords(settled: "very")
        #expect(await until { notes[note.id]?.text == "a very good day" })
        model.cancelDictation()
        #expect(notes.all == [note])

        // The note went on without the words. Restore overwrites nothing.
        let restore = try #require(model.toast)
        try notes.save(Note(id: note.id, created: note.created, text: "A bad day."))
        restore.takeBack?()
        #expect(await until { notes[note.id]?.text == "A bad day.\nclean:very" })
    }

    @Test func wordsTheKeyboardTookOverAreCleanInTheNoteToo() async {
        let session = session
        let talk = AppTalk(.init(
            session: session, running: { session.id },
            ended: { .init(id: session.id, delivered: true, isForKeyboard: true) }, clean: { heard, _ in heard },
            copy: { _ in Issue.record("copied"); return false }, tick: .milliseconds(2)), library: scratch.library, settings: scratch.settings)
        talk.start(NotePiece())
        session.words = HeardWords(settled: "see you")
        #expect(await until { notes.all.map(\.text) == ["see you"] })
        end("see you")
        #expect(notes.all.map(\.text) == ["clean:see you"])
    }

    @Test func aModeThatIsTriedOutLeavesNoNote() {
        model.dictate()
        end("just a test")
        #expect(!session.isNote && notes.all.isEmpty)
        #expect(scratch.history.all().map(\.text) == ["clean:just a test"])
        #expect(clipboard.text == "clean:just a test")
    }

    @Test func aFolderThatRefusesKeepsTheWordsElsewhere() throws {
        // A file where the folder should be.
        try Data().write(to: notes.folder)
        model.place = .dictate
        end("see you")
        #expect(talk.outcome?.isNoteLost == true && talk.outcome?.note == nil && talk.isOpen)
        #expect(scratch.history.all().map(\.text) == ["clean:see you"] && clipboard.text == "clean:see you")
    }

    @Test func deletingANoteLeavesItAndOffersUndo() async throws {
        let note = Note(text: "keep me")
        try notes.save(note)
        (model.place, model.notesPath) = (.notes, [note.id])
        model.delete(note)
        #expect(model.notesPath.isEmpty)
        #expect(await onDisk().isEmpty)
        try model.tapToast()
        #expect(await onDisk() == ["keep me"])
    }

    @Test func aNoteThatWasEmptiedIsGoneWhenTheUserLeavesIt() throws {
        let note = Note(text: "x")
        try notes.save(note)
        model.notesPath = [note.id]
        model.write(" \n", in: note)
        #expect(notes.all.count == 1)
        model.notesPath = []
        #expect(notes.all.isEmpty)
    }

    @Test func theShortcutStartsANewNoteWhateverIsOpen() throws {
        let note = Note(text: "open")
        try notes.save(note)
        (model.place, model.notesPath, model.editing) = (.notes, [note.id], WordDraft())
        model.newNote()
        #expect(session.isNote && model.editing == nil)
        end("another")
        #expect(notes[note.id] == note && notes.all.count == 2)
        #expect(model.place == .notes && model.notesPath == [notes.all[0].id] && notes.all[0].text == "clean:another")
    }
}
