import Foundation
import Testing
@testable import Onset

@MainActor
struct BarModelTests {
    let bench = BarBench()
    var bar: BarModel { bench.bar }
    var field: HostTextField { bench.field }

    // MARK: The usual way

    @Test func aTapListensAndASecondTapInsertsTheCleanText() async {
        bench.tapDictate()
        #expect(bench.state == .opening(Talk()))
        bench.say("um see", "um see you")
        #expect(bench.state == .listening(Talk()))
        #expect(field.text == "um see you")

        bench.voice.last = "um see you soon"
        bar.handle(.talkPressed)
        #expect(bench.state.isFinishing)
        await bench.settle()
        #expect(field.text == "See you soon.")
        #expect(bench.state == .inserted())
        #expect(bench.feels == [.listening, .stopped, .inserted])
        #expect(bench.announced == ["Text inserted. See you soon."])

        bench.clock.pass(1.6)
        #expect(bench.state == .undoable)
        bench.clock.pass(7)
        #expect(bench.state == .rest)
        #expect(bench.saved?.heard == "um see you soon")
        #expect(bench.saved?.text == "See you soon.")
        #expect(bench.saved?.delivered == true)
    }

    @Test func holdingListensUntilTheFingerLifts() async {
        bar.handle(.talkPressed)
        bench.say("see you")
        bench.clock.pass(0.3)
        #expect(bench.state == .listening(Talk(isHeld: true)))
        bench.voice.last = "see you"
        bar.handle(.talkReleased)
        await bench.settle()
        #expect(field.text == "See you.")
    }

    @Test func slidingAwayCancelsAndLiftingThenDoesNothing() {
        bar.handle(.talkPressed)
        bench.say("not this")
        bench.clock.pass(0.3)
        bar.handle(.talkMoved(40))
        #expect(bar.slide == 12)
        bar.handle(.talkMoved(81))
        #expect(bench.state == .cancelled())
        #expect(field.text == "")
        bar.handle(.talkReleased)
        #expect(bench.state == .cancelled())
        #expect(bench.feels.contains(.atCancelPoint))
    }

    @Test func aShortSlideBeforeHoldingIsStillATap() {
        bar.handle(.talkPressed)
        bar.handle(.talkMoved(90))
        bar.handle(.talkReleased)
        #expect(bench.state == .opening(Talk()))
    }

    @Test func aTapOnTheEmptyBarStartsAndOnTheWaveformStops() async {
        bar.handle(.toggled)
        #expect(bench.state == .opening(Talk()))
        bench.say("see you")
        bench.voice.last = "see you"
        bar.handle(.toggled)
        await bench.settle()
        #expect(field.text == "See you.")
    }

    @Test func aSlowMicrophoneSaysSoAndThenGivesUp() {
        bench.tapDictate()
        bench.clock.pass(0.6)
        #expect(bench.state == .opening(Talk(), isSlow: true))
        bench.clock.pass(5)
        #expect(bench.state == .notice(.cannotRecord))
        #expect(!bench.voice.isActive)
    }

    // MARK: Undo and Restore

    @Test(arguments: [0.1, 2.0]) func undoPutsBackTheExactSpokenWords(after wait: Double) async {
        field.before = "Hi"
        await bench.dictate("um see you")
        #expect(field.text == "Hi See you.")
        bench.clock.pass(wait)
        bar.handle(.sideTapped)
        #expect(field.text == "Hi um see you")
        #expect(bench.state == .rest)
    }

    @Test func undoLeavesAFieldThatChangedAlone() async {
        await bench.dictate("um see you")
        field.before = "Something else"
        bar.handle(.sideTapped)
        bench.clock.pass(1)
        #expect(field.text == "Something else")
        #expect(bench.state == .rest)
    }

    @Test func undoGoesOnceTheTextMovesOn() async {
        await bench.dictate("see you")
        field.before = "See you. And"
        bar.handle(.fieldChanged)
        bench.clock.pass(0.6)
        #expect(bench.state == .rest)
    }

    @Test func undoGoesAtOnceInAnotherField() async {
        await bench.dictate("see you")
        field.fieldID = UUID()
        bar.handle(.fieldChanged)
        #expect(bench.state == .rest)
    }

    @Test func ourOwnInsertionDoesNotCloseUndo() async {
        await bench.dictate("see you")
        bar.handle(.fieldChanged)
        bench.clock.pass(1)
        #expect(bench.state == .inserted())
    }

    @Test func voiceOverGetsLongerForUndo() async {
        bar.isVoiceOverRunning = true
        await bench.dictate("see you")
        bench.clock.pass(19)
        #expect(bench.state == .undoable)
        bench.clock.pass(2)
        #expect(bench.state == .rest)
    }

    @Test func cancelTakesTheWordsOutAndRestoreBringsThemBack() {
        field.before = "Hi"
        bench.tapDictate()
        bench.say("not this")
        bar.handle(.cancelTapped)
        #expect(field.text == "Hi")
        #expect(bench.state == .cancelled())
        #expect(bench.saved?.heard == "not this")
        #expect(bench.saved?.delivered == false)
        bench.clock.pass(2)
        #expect(bench.state == .cancelled(showsMode: true))
        bar.handle(.sideTapped)
        #expect(field.text == "Hi not this")
        #expect(bench.state == .rest)
        #expect(bench.saved?.delivered == true)
    }

    @Test func cancelBeforeAnyWordLeavesNothing() {
        bench.tapDictate()
        bar.handle(.cancelTapped)
        #expect(bench.state == .rest)
        #expect(bench.saved == nil && !bench.voice.isActive)
    }

    @Test func aFieldThatAnswersLateIsWaitedFor() {
        bench.tapDictate()
        field.fallBehind()
        bench.say("um", "um see")
        #expect(field.text == "um")
        field.catchUp()
        bench.clock.pass(0.06)
        #expect(field.text == "um see")

        field.fallBehind()
        bench.say("um see you")
        bar.handle(.cancelTapped)
        #expect(field.text == "um see you")
        field.catchUp()
        bench.clock.pass(0.06)
        #expect(field.text == "")
    }

    // MARK: Finishing

    @Test func keepAsSpokenLeavesTheWordsAsTheyWere() async {
        bench.holdRewrite()
        await bench.dictate("um see you")
        #expect(bench.state.isFinishing)
        bench.clock.pass(0.2)
        #expect(bench.state == .finishing(isSlow: true))
        bar.handle(.keepAsSpokenTapped)
        #expect(field.text == "um see you")
        #expect(bench.state == .rest)
        #expect(bench.saved?.text == "um see you" && bench.saved?.delivered == true)
        await bench.answerRewrite("Too late")
        #expect(field.text == "um see you")
    }

    @Test func keepAsSpokenStillGetsTheLastWords() async {
        bench.tapDictate()
        bench.say("um see")
        bar.handle(.talkPressed)
        bar.handle(.keepAsSpokenTapped)
        bench.voice.finish("um see you")
        #expect(field.text == "um see you")
        #expect(bench.state == .rest)
    }

    @Test func aSlowRewriterIsReplacedByTheRules() async {
        bench.holdRewrite()
        await bench.dictate("um see you")
        bench.clock.pass(2.1)
        #expect(field.text == "See you.")
        #expect(bench.state == .inserted())
        await bench.answerRewrite("Too late")
        #expect(field.text == "See you.")
        #expect(bench.saved?.text == "See you.")
    }

    @Test func aModeChosenWhileTalkingCountsForTheWholeDictation() async {
        bench.tapDictate()
        bench.say("um see")
        bar.handle(.modeTapped)
        #expect(bar.isChoosingMode && bench.state.isListening)
        bar.handle(.modeChosen("raw"))
        #expect(!bar.isChoosingMode && bench.state.isListening)
        bench.voice.last = "um see you"
        bar.handle(.talkPressed)
        #expect(field.text == "um see you")
        #expect(bench.preferences.mode == "raw")
        #expect(bench.saved?.mode == "raw")
    }

    @Test func fillersAloneAreKeptRatherThanLost() async {
        await bench.dictate("um")
        #expect(field.text == "um")
    }

    // MARK: Notices

    @Test func eightSecondsWithoutAWordIsNoticed() {
        bench.tapDictate()
        bench.voice.last = ""
        for second in 1...9 {
            bench.voice.phase = .listening
            if second == 1 { bar.handle(.fieldChanged) }
            bench.voice.seconds = Double(second)
            bench.voice.levels.append(0.1)
            if second == 1 { bench.voice.onWords?("") }
            bench.clock.pass(1)
        }
        #expect(bench.state == .notice(.nothingHeard))
        #expect(field.text == "" && bench.saved == nil)
        bar.handle(.noticeTapped)
        #expect(bench.state == .opening(Talk()))
    }

    @Test(arguments: [
        (ListeningProblem.microphoneDenied, Notice.microphoneDenied),
        (.needsApp, .cannotRecord), (.languageUnavailable, .languageMissing),
        (.interrupted, .microphoneBusy), (.silent, .nothingHeard), (.fullAccessNeeded, .needsFullAccess),
        (.speechUnavailable, .recognizerFailed), (.failed("x"), .recognizerFailed),
    ]) func whatWentWrongIsSaid(problem: ListeningProblem, notice: Notice) {
        bench.tapDictate()
        bench.voice.finish("", problem: problem)
        #expect(bench.state == .notice(notice))
        bar.handle(.typed)
        #expect(bench.state == .rest)
    }

    @Test func withoutFullAccessTheKeysWorkAndDictateExplains() {
        bar.handle(.appeared(hasFullAccess: false))
        #expect(bench.state == .notice(.needsFullAccess))
        bar.handle(.typed)
        #expect(bench.state == .rest)
        bench.tapDictate()
        #expect(bench.state == .notice(.needsFullAccess))
        #expect(!bench.voice.isActive)
        bar.handle(.noticeTapped)
        #expect(bench.state == .fullAccessSteps)
        bar.handle(.noticeTapped)
        #expect(bench.opened == [.settings])
        bar.handle(.stepsClosed)
        #expect(bench.state == .rest)
    }

    @Test func theAppOpensOnlyOnATapAndSaysWhatToDoWhenItDoesNot() {
        bench.tapDictate()
        bench.voice.finish("", problem: .needsApp)
        #expect(bench.opened.isEmpty)
        bar.handle(.noticeTapped)
        #expect(bench.opened == [.dictation])
        bench.clock.pass(1.1)
        #expect(bench.state == .notice(.cannotRecord, didNotOpen: true))
        #expect(BarCopy.text(for: .cannotRecord, didNotOpen: true).line == "Open the Onset app, then come back.")
    }

    @Test func aDownloadShowsUntilItEnds() {
        bar.handle(.languageDownload(percent: 42, isRunning: true))
        #expect(bench.state == .notice(.languageDownloading(percent: 42)))
        bar.handle(.languageDownload(percent: 60, isRunning: true))
        #expect(bench.state == .notice(.languageDownloading(percent: 60)))
        bar.handle(.languageDownload(percent: nil, isRunning: false))
        #expect(bench.state == .rest)
    }

    // MARK: Suggestions

    @Test func suggestionsShowWhileTypingAndGoAfterAPause() {
        bar.suggestions = [Suggestion(text: "entrance")]
        #expect(bar.shownSuggestions.isEmpty)
        bar.handle(.typed)
        #expect(bar.shownSuggestions.count == 1)
        bench.clock.pass(4)
        bar.handle(.typed)
        bench.clock.pass(4)
        #expect(bar.shownSuggestions.count == 1)
        bench.clock.pass(2)
        #expect(bar.shownSuggestions.isEmpty)
    }
}
