import Foundation
import Testing
@testable import Onset

/// Whatever ends a dictation, its words are in the field, in History or under a button.
@MainActor
struct BarWordsSafeTests {
    let bench = BarBench()
    var bar: BarModel { bench.bar }
    var field: HostTextField { bench.field }

    private func talk(_ words: String...) {
        bench.tapDictate()
        for text in words { bench.say(text) }
    }
    private func stop() { bar.handle(.talkPressed); bar.handle(.talkReleased) }

    @Test func wordsAreSavedBeforeTheFieldIsTouched() async {
        var seen: [String?] = []
        talk("um see you")
        field.onChange = { [bench] in seen.append(bench.saved?.text) }
        bench.voice.last = "um see you soon"
        stop()
        await bench.settle()
        #expect(!seen.isEmpty && seen.allSatisfy { $0 == "See you soon." })
        #expect(field.text == "See you soon.")
    }

    @Test func wordsAreSavedBeforeCancelTakesThemOut() {
        talk("not", "not this")
        var seen: [String?] = []
        field.onChange = { [bench] in seen.append(bench.saved?.heard) }
        bar.handle(.cancelTapped)
        #expect(!seen.isEmpty && seen.allSatisfy { $0 == "not this" })
    }

    @Test func aDraftIsKeptWhileTheUserTalks() {
        talk("one")
        bench.clock.pass(3)
        bench.say("one two three")
        #expect(bench.saved?.heard == "one two three")
        #expect(bench.saved?.delivered == false)
    }

    // MARK: Keys

    @Test func aKeyEndsTheDictationAndKeepsTheWordsAsSpoken() async {
        talk("um see you")
        bar.handle(.typed)
        #expect(bench.state == .rest)
        field.before += "!"
        bench.voice.finish("um see you")
        await bench.settle()
        #expect(field.text == "um see you!")
        #expect(bench.saved?.text == "See you.")
        #expect(bench.saved?.delivered == true)
        #expect(!bench.voice.isActive)
    }

    @Test func aKeyWhileTheWordsAreInTheBarOffersThem() async {
        field.selectedText = "old"
        talk("um see you")
        #expect(bench.state == .listening(Talk(wordsInBar: true)))
        bar.handle(.typed)
        field.insertText("x")
        bench.voice.finish("um see you")
        await bench.settle()
        #expect(bench.state == .notice(.wordsSafe(afterClosing: false)))
        bar.handle(.noticeTapped)
        #expect(field.text == "x See you.")
        #expect(bench.saved?.delivered == true)
    }

    @Test func aKeyAfterTheWordsMovedToTheBarKeepsThemUnderInsertLast() async {
        bench.preferences.saveHistory = false
        talk("um see")
        field.before = "um see that"
        bench.say("um see you")
        bench.clock.pass(0.6)
        bar.handle(.typed)
        bench.voice.finish("um see you")
        await bench.settle()
        #expect(field.text == "um see that")
        bar.handle(.modeTapped)
        #expect(bar.lastText == "See you.")
    }

    @Test func aKeyWhileRewritingLeavesTheFieldToTheUser() async {
        bench.holdRewrite()
        await bench.dictate("um see you")
        #expect(bench.state.isFinishing)
        bar.handle(.typed)
        field.before += "!"
        #expect(bench.state == .rest)
        await bench.answerRewrite("Rewritten")
        #expect(field.text == "um see you!")
        #expect(bench.saved?.text == "Rewritten")
    }

    // MARK: The field

    @Test func sendingTheMessageWhileTalkingInsertsNothingMore() async {
        talk("um see you")
        field.before = ""
        bar.handle(.fieldChanged)
        bench.clock.pass(0.35)
        #expect(bench.voice.stops == 1)
        bench.voice.finish("um see you soon")
        await bench.settle()
        #expect(field.text == "")
        #expect(bench.state == .rest)
        #expect(bench.saved?.heard == "um see you soon")
    }

    @Test func sendingTheMessageWhileRewritingInsertsNothingMore() async {
        bench.holdRewrite()
        await bench.dictate("um see you")
        field.before = ""
        bar.handle(.fieldChanged)
        bench.clock.pass(0.35)
        #expect(bench.state == .rest)
        await bench.answerRewrite("Rewritten")
        #expect(field.text == "" && bench.state == .rest)
        #expect(bench.saved?.delivered == true)
    }

    @Test func sendingRightBeforeTheTextArrivesInsertsNothing() async {
        talk("um see you")
        bar.handle(.fieldChanged)
        bench.voice.last = "um see you"
        stop()
        field.before = ""
        await bench.settle()
        bench.clock.pass(1)
        #expect(field.text == "")
        #expect(bench.state == .rest)
    }

    @Test func anEmptyMomentThatPassesIsNotASend() {
        talk("um see you")
        field.before = ""
        bar.handle(.fieldChanged)
        bench.clock.pass(0.1)
        field.before = "um see you"
        bar.handle(.fieldChanged)
        bench.clock.pass(1)
        #expect(bench.state.isListening)
    }

    @Test func textThatChangedAroundOursIsNeverDeleted() async {
        talk("um see you")
        field.before = "um see you there"
        bench.say("um see you soon")
        bench.clock.pass(0.6)
        #expect(bench.state == .listening(Talk(wordsInBar: true)))
        bench.voice.last = "um see you soon"
        stop()
        await bench.settle()
        #expect(bench.state == .notice(.wordsSafe(afterClosing: false)))
        #expect(field.text == "um see you there")
        #expect(bench.saved?.text == "See you soon.")
        #expect(bench.saved?.delivered == false)
        bar.handle(.noticeTapped)
        #expect(field.text == "um see you there See you soon.")
        #expect(bench.state == .inserted())
        bar.handle(.sideTapped)
        #expect(field.text == "um see you there um see you soon")
    }

    @Test func anotherFieldGetsTheWordsOnlyWhenAsked() async {
        talk("um see you")
        (field.fieldID, field.before) = (UUID(), "")
        bar.handle(.fieldChanged)
        bench.voice.last = "um see you"
        stop()
        await bench.settle()
        #expect(field.text == "")
        #expect(bench.state == .notice(.wordsSafe(afterClosing: false)))
        bar.handle(.noticeTapped)
        #expect(field.text == "See you.")
    }

    @Test func safeWordsStayUnderInsertLastWithHistoryOff() async {
        bench.preferences.saveHistory = false
        talk("um see you")
        field.before = "other"
        bench.voice.last = "um see you"
        stop()
        await bench.settle()
        bench.clock.pass(1)
        #expect(bench.state == .notice(.wordsSafe(afterClosing: false)))
        bench.clock.pass(25)
        #expect(bench.state == .rest)
        #expect(bench.saved == nil)
        bar.handle(.modeTapped)
        #expect(bar.lastText == "See you.")
        bar.handle(.insertLastTapped)
        #expect(field.text == "other See you.")
        bar.handle(.modeTapped)
        #expect(bar.lastText == nil)
    }

    @Test func aSelectionIsReplacedOnceByTheCleanText() async {
        (field.before, field.selectedText) = ("Hi ", "old")
        var changes = 0
        field.onChange = { changes += 1 }
        bench.tapDictate()
        bench.voice.say("um see")
        bench.voice.say("um see you")
        #expect(changes == 0 && bench.state == .listening(Talk(wordsInBar: true)))
        bench.voice.last = "um see you"
        stop()
        await bench.settle()
        #expect(changes == 1)
        #expect(field.text == "Hi See you." && field.selectedText == nil)
    }

    @Test func aFieldThatTakesNoLiveWordsGetsTheTextAtTheEnd() async {
        field.takesLiveWords = false
        talk("um see you")
        #expect(field.text == "" && bench.state.isTall)
        bench.voice.last = "um see you"
        stop()
        await bench.settle()
        #expect(field.text == "See you.")
    }

    @Test func textInsertedAtTheEndGoesWhereTheCursorIsByThen() async {
        field.takesLiveWords = false
        talk("um see you")
        field.before = "Hi"
        bench.voice.last = "um see you"
        stop()
        await bench.settle()
        #expect(field.text == "Hi See you.")
    }

    @Test func aPrivateFieldLeavesNoTrace() async {
        field.isPrivate = true
        await bench.dictate("um see you")
        #expect(field.text == "See you.")
        #expect(bench.saved == nil)
    }

    // MARK: The keyboard goes away

    @Test func hidingSavesAtOnceAndTouchesNothing() {
        talk("um see you")
        bar.handle(.hidden)
        // The last words never come: iOS stopped the process.
        #expect(bench.saved?.text == "See you.")
        #expect(bench.saved?.delivered == false)
        #expect(field.text == "um see you")
        #expect(bench.voice.stops == 1)
    }

    @Test func theSameFieldOffersTheWordsAgainAndAnotherDoesNot() async {
        talk("um see you")
        bar.handle(.hidden)
        bench.voice.finish("um see you soon")
        await bench.settle()
        #expect(field.text == "um see you")
        #expect(bench.saved?.text == "See you soon.")

        let first = field.fieldID
        bench.replaceBar()
        field.fieldID = UUID()
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .rest)
        bar.handle(.hidden)
        field.fieldID = first
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .notice(.wordsSafe(afterClosing: true)))
        // The spoken words are still there, so the clean text takes their place.
        bar.handle(.noticeTapped)
        #expect(field.text == "See you soon.")
        #expect(bench.saved?.delivered == true)
    }

    @Test func aNewKeyboardOffersTheWordsBeforeTheLastOnesCame() async {
        talk("um see you")
        bar.handle(.hidden)
        bench.replaceBar()
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .notice(.wordsSafe(afterClosing: true)))
        bar.handle(.noticeTapped)
        #expect(field.text == "See you.")
        bench.voice.finish("um see you")
        await bench.settle()
        #expect(bench.saved?.delivered == true)
        bar.handle(.hidden)
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .rest)
    }

    @Test func hidingWhileRewritingStillFinishesTheText() async {
        bench.holdRewrite()
        await bench.dictate("um see you")
        bar.handle(.hidden)
        #expect(bench.saved?.text == "See you.")
        #expect(bar.isBusy)
        await bench.answerRewrite("Rewritten")
        #expect(bench.saved?.text == "Rewritten")
        #expect(field.text == "um see you" && !bar.isBusy)
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .notice(.wordsSafe(afterClosing: true)))
    }

    @Test func hidingBeforeTheFirstWordClosesTheMicrophone() {
        bench.tapDictate()
        bar.handle(.hidden)
        #expect(bench.voice.stops == 1 && bench.state == .rest)
        bench.voice.finish("late words")
        #expect(bench.saved?.heard == "late words")
    }

    // MARK: The dictation ends by itself

    @Test func aCallKeepsTheWordsSoFar() async {
        talk("um see you")
        bench.voice.finish("um see you", problem: .interrupted)
        await bench.settle()
        #expect(field.text == "See you.")
        #expect(bench.state == .inserted(wasInterrupted: true))
    }

    @Test func aRecognizerThatNeverAnswersLosesNothing() async {
        talk("um see you")
        stop()
        bench.clock.pass(9.1)
        await bench.settle()
        #expect(field.text == "See you.")
        #expect(bench.saved?.heard == "um see you")
        #expect(!bench.voice.isActive)
    }

    @Test func anEmptyLastAnswerDoesNotWipeTheWords() async {
        talk("um see you", "")
        bench.voice.last = ""
        stop()
        await bench.settle()
        #expect(field.text == "See you.")
    }

    @Test func aMicrophoneThatStopsDeliveringEndsTheDictation() {
        talk("um see you")
        for second in 1...3 {
            bench.voice.seconds = Double(second)
            bench.clock.pass(1)
        }
        #expect(bench.state.isListening)
        #expect(bar.secondsSpoken == 3)
        bench.clock.pass(2.5)
        #expect(bench.voice.stops == 1 && bench.state.isFinishing)
    }

    @Test(arguments: [(29, 0), (31, 1)]) func aLongSilenceEndsTheDictation(seconds: Int, stops: Int) {
        talk("um see you")
        for second in 1...seconds {
            bench.voice.seconds = Double(second)
            bench.clock.pass(1)
        }
        #expect(bench.voice.stops == stops)
    }

    @Test func fiveMinutesAreTheMost() {
        talk("one")
        for second in 1...301 {
            bench.voice.seconds = Double(second)
            if second % 10 == 0, bench.state.isListening { bench.say("word \(second)") }
            bench.clock.pass(1)
        }
        #expect(bench.voice.stops == 1)
    }

    // MARK: One dictation after another

    @Test func theNextDictationWaitsForTheLastWordsOfTheOneBefore() async {
        talk("first")
        bar.handle(.typed)
        field.before += "."
        bench.tapDictate()
        #expect(bench.state == .opening(Talk()))
        #expect(bench.voice.starts == 1)
        bench.voice.finish("first words")
        await bench.settle()
        #expect(bench.saved?.heard == "first words")
        #expect(bench.voice.starts == 2)
        bench.say("second")
        #expect(field.text == "first. second")
        bench.voice.last = "second"
        stop()
        await bench.settle()
        #expect(field.text == "first. Second.")
        #expect(bench.history.all().count == 2)
    }

    @Test func cancellingTheWaitingOneLeavesTheOneBeforeAlone() async {
        talk("first")
        bar.handle(.typed)
        bench.tapDictate()
        bar.handle(.cancelTapped)
        #expect(bench.state == .rest && bench.voice.isActive)
        bench.voice.finish("first")
        await bench.settle()
        #expect(bench.saved?.heard == "first" && bench.voice.starts == 1)
        #expect(bench.state == .rest)
    }

    @Test func aNewDictationClosesTheUndoOfTheOneBefore() async {
        await bench.dictate("see you")
        bench.tapDictate()
        #expect(bench.state == .opening(Talk()))
        bar.handle(.cancelTapped)
        #expect(field.text == "See you." && bench.state == .rest)
    }

    // MARK: The app listens instead

    @Test func aDictationTheAppStartedGoesOnInTheField() async {
        bench.app.start(mode: "clean")
        bench.app.phase = .listening
        bench.app.words = HeardWords(open: "um see")
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .listening(Talk()))
        #expect(field.text == "um see")
        bench.app.say("um see you")
        bench.app.last = "um see you"
        stop()
        await bench.settle()
        #expect(field.text == "See you.")
    }

    @Test func wordsTheAppFinishedOnTheWayBackLandInTheField() async {
        field.before = "Hi"
        bench.app.finish("um see you")
        await bench.settle()
        #expect(field.text == "Hi See you.")
        #expect(bench.state == .inserted() && bench.saved?.delivered == true)
    }

    @Test func wordsOfTheAppDoNotDisturbANewDictation() async {
        talk("one")
        bench.app.finish("um see you")
        await bench.settle()
        #expect(bench.state == .listening(Talk()) && field.text == "one")
        #expect(bench.history.all().map(\.heard).contains("um see you"))
        bench.voice.last = "one"
        stop()
        await bench.settle()
        #expect(field.text == "One.")
    }

    @Test func aHiddenKeyboardTakesNothingFromTheApp() {
        bar.handle(.hidden)
        #expect(bench.app.onFinish == nil)
    }

    @Test func theAppListensWhenItIsReadyAndTheKeyboardWhenItIsNot() async {
        bench.isAppReady = true
        bench.tapDictate()
        #expect(bench.app.starts == 1 && bench.voice.starts == 0)
        bench.app.finish("", problem: .needsApp)
        #expect(bench.voice.starts == 1 && bench.state == .opening(Talk()))
        bench.say("um see you")
        #expect(field.text == "um see you")
    }
}
