import Foundation
import OnsetText
import Testing
@testable import Onset

struct AppModelTests {
    let scratch = Scratch()
    let session = FakeSession()
    let model: AppModel

    init() {
        scratch.settings.finishedSetup = true
        model = AppModel(
            settings: scratch.settings, library: scratch.library,
            talk: .init(session: session, clean: { heard, _ in heard }, copy: { _ in true }),
            speech: .init(supported: { [] }, isInstalled: { _ in false }, install: { _, _ in }),
            microphone: .init(access: { .allowed }, ask: {}))
    }

    @Test func dictateIsATabThatReturnsToTheOneBefore() {
        model.place = .vocabulary
        model.place = .dictate
        #expect(session.isActive && model.talk.isOpen && model.place == .dictate)
        model.cancelDictation()
        #expect(!session.isActive && model.place == .vocabulary)
    }

    @Test func undoBringsBackADeletedDictation() async throws {
        let dictation = try scratch.keyboardSaves("keep me")
        await model.activate()
        model.delete(dictation)
        #expect(model.library.dictations.isEmpty && scratch.history.all().isEmpty)
        try #require(model.toast).takeBack()
        #expect(model.library.dictations == [dictation] && scratch.history.all() == [dictation])
    }

    @Test func undoBringsBackADeletedWord() throws {
        let term = Term(id: "1", term: "Kestrel", heardAs: ["castrol"])
        try model.library.save(term)
        model.delete(term)
        #expect(model.library.terms.isEmpty)
        try #require(model.toast).takeBack()
        #expect(model.library.terms == [term])
    }

    @Test func restoreShowsTheCancelledWords() async throws {
        model.dictate()
        session.words = HeardWords(settled: "see you")
        model.cancelDictation()
        try #require(model.toast).takeBack()
        #expect(await until { model.talk.outcome?.shown == "see you" })
        #expect(model.place == .dictate)
    }

    @Test func undoIsOfferedForAWhile() async throws {
        model.undoSeconds = 0.02
        try model.library.save(Term(id: "1", term: "Kestrel", heardAs: []))
        model.delete(model.library.terms[0])
        #expect(model.toast != nil)
        #expect(await until { model.toast == nil })
    }

    @Test func aFailedDeleteIsSaidAndOffersNoUndo() {
        model.delete(Dictation.sample("never saved"))
        #expect(model.failure != nil && model.toast == nil)
        model.hasFailure = false
        #expect(model.failure == nil)
    }

    @Test func setupShowsOnceUnlessAStepIsOpened() {
        #expect(model.setup == nil)
        model.openSetup(at: .speech)
        #expect(model.setup?.step == .speech && model.setup?.isSingle == true)
    }

    @Test func whatTheKeyboardAskedForInTheMiddleOfSetupLeadsBackToSetup() throws {
        scratch.settings.finishedSetup = false
        scratch.settings.setupStep = SetupStep.practice.rawValue
        model.open(URL(string: "onset://language")!)
        let asked = try #require(model.setup)
        #expect(asked.step == .speech && asked.isSingle)
        asked.next()
        #expect(asked.isDone)
        model.closeSetup()
        // Without setup and without the tabs, which wait for its end, the screen would be empty.
        #expect(model.setup?.step == .practice && model.setup?.isSingle == false)

        model.setup?.next()
        #expect(model.setup?.isDone == true && scratch.settings.finishedSetup)
        model.closeSetup()
        #expect(model.setup == nil)
    }

    @Test func whatWasDictatedInSetupIsInHistoryAfterwards() async throws {
        await model.activate()
        model.openSetup(at: .practice)
        let dictation = try scratch.keyboardSaves("my first")
        model.closeSetup()
        #expect(await until { model.library.dictations == [dictation] })
    }

    @Test(arguments: ["onset://language", "onset://microphone", "onset://listen", "onset://show"])
    func aLinkClosesTheSheetThatWouldCoverItsPage(_ link: String) {
        (model.fixing, model.editing) = (FixDraft(.sample("open")), WordDraft())
        model.open(URL(string: link)!)
        #expect(model.fixing == nil && model.editing == nil)
    }

    @Test func whatWasTypedInASheetThatALinkClosedIsStillThere() {
        let dictation = Dictation.sample("open")
        model.editWord()
        model.editing?.term = "Kestr"
        model.open(URL(string: "onset://listen")!)
        model.fixWord(in: dictation)
        model.fixing?.text = "Open"
        model.open(URL(string: "onset://listen")!)

        model.editWord(Term(id: "another", term: "Osei", heardAs: []))
        #expect(model.editing?.term == "Osei")
        model.editWord()
        #expect(model.editing?.term == "Kestr")
        model.fixWord(in: dictation)
        #expect(model.fixing?.text == "Open")
        // Once: closing the sheet by hand discards it.
        (model.fixing, model.editing) = (nil, nil)
        model.editWord()
        model.fixWord(in: dictation)
        #expect(model.editing?.term == "" && model.fixing?.text == dictation.text)
    }

    @Test func aDictationFromOutsideIsNotCoveredByASheet() {
        model.editing = WordDraft()
        session.start(mode: "clean")
        model.showDictation()
        #expect(model.editing == nil && model.place == .dictate)
    }
}

struct WordDraftTests {
    @Test func whatIsSavedIsTidy() {
        var draft = WordDraft()
        draft.term = "  Kestrel "
        draft.mishearings = ["castrol", " ", "Castrol", "Kestrel", "kestral "].map { .init(text: $0) }
        #expect(draft.saved.term == "Kestrel" && draft.saved.heardAs == ["castrol", "kestral"])
    }

    @Test func aWordNeedsASpelling() {
        var draft = WordDraft()
        draft.term = " \n"
        #expect(!draft.canSave)
        draft.term = "Dr. Osei"
        #expect(draft.canSave)
    }

    @Test func editingKeepsTheWordTheSameWord() throws {
        let scratch = Scratch()
        try scratch.library.save(Term(id: "7", term: "Marlow", heardAs: ["marlo"]))
        var draft = WordDraft(scratch.library.terms[0])
        draft.term = "Marlowe"
        try scratch.library.save(draft.saved)
        #expect(scratch.library.terms == [Term(id: "7", term: "Marlowe", heardAs: ["marlo"])])
    }

    @Test(arguments: [
        (ListeningProblem.microphoneDenied, TalkNotice.Action.openSettings), (.languageUnavailable, .download),
        (.silent, .dictate), (.interrupted, .dictate), (.failed("x"), .dictate),
    ])
    func everyProblemHasItsWayOut(_ problem: ListeningProblem, _ action: TalkNotice.Action) {
        let notice = TalkNotice(problem, language: "English")
        #expect(notice.action == action && !notice.title.isEmpty && !notice.line.isEmpty)
    }
}
