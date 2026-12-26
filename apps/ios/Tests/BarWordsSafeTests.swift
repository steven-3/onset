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

    @Test func aPrivateFieldIsNotTheAppsBusiness() {
        (field.isPrivate, bench.isAppReady) = (true, true)
        bench.tapDictate()
        #expect(bench.app.starts == 0 && bench.voice.starts == 1)
    }

    enum Leaving: CaseIterable { case cancel, key, hiding }

    @Test(arguments: Leaving.allCases) func privateWordsAreOfferedOnlyWhereTheyWereSpoken(_ leaving: Leaving) async {
        (field.isPrivate, field.takesLiveWords) = (true, false)
        talk("um four two")
        switch leaving {
        case .cancel: bar.handle(.cancelTapped)
        case .key: bar.handle(.typed)
        case .hiding: bar.handle(.hidden)
        }
        if leaving != .cancel { bench.voice.finish("um four two") }
        await bench.settle()
        bench.clock.pass(25)

        let secret = field.fieldID
        (field.fieldID, field.isPrivate) = (UUID(), false)
        bar.handle(.hidden)
        bar.handle(.appeared(hasFullAccess: true))
        bar.handle(.modeTapped)
        #expect(bar.lastText == nil && bench.saved == nil)
        bar.handle(.modeTapped)

        (field.fieldID, field.isPrivate) = (secret, true)
        bar.handle(.hidden)
        bar.handle(.appeared(hasFullAccess: true))
        bar.handle(.typed)
        bar.handle(.modeTapped)
        #expect(bar.lastText == "Four two.")
    }

    /// The user goes to another field before the words are ready, or while they are on offer.
    @Test(arguments: [true, false]) func privateWordsAreNotOfferedInTheFieldTheUserWentTo(_ isOnOffer: Bool) async {
        (field.isPrivate, field.takesLiveWords) = (true, false)
        let secret = field.fieldID
        if isOnOffer {
            talk("um four two")
            bar.handle(.hidden)
            bench.voice.finish("um four two")
            await bench.settle()
            bar.handle(.appeared(hasFullAccess: true))
            #expect(bench.state == .notice(.wordsSafe(afterClosing: true)))
        } else {
            bench.holdRewrite()
            await bench.dictate("um four two")
        }
        (field.fieldID, field.isPrivate) = (UUID(), false)
        bar.handle(.fieldChanged)
        if !isOnOffer { await bench.answerRewrite("Four two.") }
        #expect(bench.state == .rest)
        bar.handle(.noticeTapped)
        bar.handle(.modeTapped)
        #expect(bar.lastText == nil && field.text == "")
        bar.handle(.modeTapped)

        (field.fieldID, field.isPrivate) = (secret, true)
        bar.handle(.modeTapped)
        #expect(bar.lastText == "Four two.")
    }

    @Test(arguments: [true, false], [true, false])
    func aPrivateOfferCannotFollowTheCursor(fieldChangedFirst: Bool, sameIdentifier: Bool) {
        (field.isPrivate, field.takesLiveWords) = (true, false)
        talk("um four two")
        bar.handle(.cancelTapped)
        bar.handle(.modeTapped)
        #expect(bar.lastText == "Four two.")

        // A tap on the open panel can reach the keyboard before iOS reports the move.
        if !sameIdentifier { field.fieldID = UUID() }
        field.isPrivate = false
        let spoken = bench.announced
        bar.readText()
        #expect(bench.announced == spoken)
        if fieldChangedFirst {
            bar.handle(.fieldChanged)
            #expect(bar.lastText == nil)
        }
        bar.handle(.insertLastTapped)
        #expect(field.text.isEmpty)
        #expect(bar.lastText == nil && bench.saved == nil)
    }

    @Test func theOriginalPrivateFieldStillGetsItsOwnCancelledWords() {
        (field.isPrivate, field.takesLiveWords) = (true, false)
        talk("um four two")
        bar.handle(.cancelTapped)
        bar.handle(.modeTapped)
        bar.handle(.fieldChanged)
        bar.handle(.insertLastTapped)
        #expect(field.text == "Four two." && bar.lastText == nil && bench.saved == nil)
    }

    @Test(arguments: [true, false])
    func twoMissingIdentifiersDoNotProveItIsTheSamePrivateField(anotherPrivateField: Bool) async {
        (field.fieldID, field.isPrivate, field.takesLiveWords) = (nil, true, false)
        bench.holdRewrite()
        await bench.dictate("um four two")
        field.isPrivate = anotherPrivateField
        bar.handle(.fieldChanged)
        await bench.answerRewrite("Four two.")
        bar.handle(.noticeTapped)
        #expect(field.text.isEmpty)
        #expect(offered == nil && bench.saved == nil)
    }

    @Test func wordsInFrontOfAWordKeepTheirDistance() async {
        (field.before, field.after) = ("Hi ", "there")
        await bench.dictate("um see you")
        #expect(field.text == "Hi See you. there")
        bar.handle(.sideTapped)
        #expect(field.text == "Hi um see you there")
    }

    @Test func aSelectionMadeBeforeTheFirstWordWaitsForTheEnd() async {
        bench.tapDictate()
        field.selectedText = "mine"
        bench.say("um see")
        #expect(field.selectedText == "mine" && bench.state == .listening(Talk(wordsInBar: true)))
    }

    // MARK: Scripts whose characters a backspace takes apart

    @Test func hindiWaitsInTheBarAndIsInsertedOnce() async {
        field.before = "Hi"
        // The first word has no vowel signs, and goes into the field like any other.
        talk("कल", "कल मिलत", "कल मिलते हैं")
        #expect(bench.state == .listening(Talk(wordsInBar: true)) && field.text == "Hi कल")
        bench.voice.last = "कल मिलते हैं सर"
        stop()
        await bench.settle()
        #expect(field.text == "Hi कल मिलते हैं सर.")
        #expect(bench.state == .inserted())
        // What cannot be taken back stays whole.
        bar.handle(.sideTapped)
        #expect(field.text.hasPrefix("Hi कल मिलते हैं सर"))
    }

    // MARK: An app that shows only the end of its text

    private let spoken = "um hello Sam. I am late", clean = "Hello Sam. I am late."

    /// Talks in a field that shows one sentence, and stops with the text half replaced.
    private func stopHalfWay() async {
        field.shows = \.currentSentence
        field.before = "Dear all, "
        await bench.dictate(spoken)
        #expect(field.text == "Dear all, um hello Sam. " && bench.state.isFinishing)
    }

    @Test(arguments: [false, true]) func theWholeTextIsReplacedWhereOnlyItsEndShows(sentences: Bool) async {
        field.shows = sentences ? \.currentSentence : { String($0.suffix(7)) }
        field.before = "Dear all, "
        await bench.dictate(spoken)
        bar.handle(.fieldChanged)
        bench.clock.pass(0.8)
        #expect(field.text == "Dear all, " + clean && bench.state == .inserted())
        #expect(bench.saved?.delivered == true)
        bar.handle(.sideTapped)
        bench.clock.pass(1)
        #expect(field.text == "Dear all, " + spoken && bench.state == .rest)
        #expect(bench.saved?.delivered == true)
    }

    @Test func cancelTakesOutWhatDoesNotShowAtOnce() {
        field.shows = \.currentSentence
        talk(spoken)
        bar.handle(.cancelTapped)
        bar.handle(.fieldChanged)
        bench.clock.pass(0.8)
        #expect(field.text == "" && bench.state == .cancelled())
        bar.handle(.sideTapped)
        #expect(field.text == spoken)
    }

    @Test func aFieldThatLooksEmptyHalfWayWasNotSent() async {
        field.shows = \.currentSentence
        bench.tapDictate()
        bench.say(spoken)
        bench.voice.last = spoken
        stop()
        await bench.settle()
        field.shows = { _ in "" }
        bar.handle(.fieldChanged)
        bench.clock.pass(0.4)
        #expect(bench.state.isFinishing)
        field.shows = \.currentSentence
        bench.clock.pass(0.1)
        #expect(field.text == clean && bench.state == .inserted())
    }

    @Test func aFieldThatStaysEmptyHalfWayOffersAllTheWordsAndInsertDoublesNothing() async {
        await stopHalfWay()
        field.shows = { _ in "" }
        bar.handle(.fieldChanged)
        bench.clock.pass(1)
        #expect(bench.state == .notice(.wordsSafe(afterClosing: false)))
        #expect(bench.saved?.text == clean && bench.saved?.delivered == false)
        field.shows = \.currentSentence
        bar.handle(.noticeTapped)
        bench.clock.pass(0.8)
        #expect(field.text == "Dear all, " + clean && bench.state == .inserted())
        #expect(bench.saved?.delivered == true)
    }

    @Test func aKeyHalfWayOffersAllTheWords() async {
        await stopHalfWay()
        bar.handle(.typed)
        field.insertText("x")
        bench.clock.pass(1)
        #expect(field.text == "Dear all, um hello Sam. x")
        #expect(bench.state == .notice(.wordsSafe(afterClosing: false)))
        #expect(bench.saved?.text == clean && bench.saved?.delivered == false)
        bar.handle(.noticeTapped)
        #expect(field.text == "Dear all, um hello Sam. x " + clean)
    }

    @Test func hidingHalfWayOffersAllTheWordsOnReturn() async {
        await stopHalfWay()
        bar.handle(.hidden)
        bench.clock.pass(1)
        #expect(field.text == "Dear all, um hello Sam. " && bench.saved?.delivered == false)
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .notice(.wordsSafe(afterClosing: true)))
        bar.handle(.noticeTapped)
        bench.clock.pass(1)
        #expect(field.text == "Dear all, " + clean)
    }

    enum Interruption: CaseIterable { case key, hiding, dictate, otherField }

    @Test(arguments: Interruption.allCases) func undoThatStopsHalfWayLosesNothing(_ interruption: Interruption) async {
        bench.preferences.saveHistory = false
        field.shows = \.currentSentence
        await bench.dictate(spoken)
        bench.clock.pass(1)
        #expect(field.text == clean)
        bar.handle(.sideTapped)
        #expect(field.text == "Hello Sam. ")
        switch interruption {
        case .key: bar.handle(.typed)
        case .hiding:
            bar.handle(.hidden)
            bar.handle(.appeared(hasFullAccess: true))
            #expect(bench.state == .notice(.wordsSafe(afterClosing: true)))
            bar.handle(.typed)
        case .dictate:
            bench.tapDictate()
            bar.handle(.cancelTapped)
        case .otherField:
            field.fieldID = UUID()
            bar.handle(.fieldChanged)
        }
        bench.clock.pass(1)
        #expect(bench.state == .rest && field.text == "Hello Sam. ")
        bar.handle(.modeTapped)
        #expect(bar.lastText == clean)
    }

    @Test func undoThatLosesItsPlaceHalfWayOffersTheSpokenWords() async {
        field.shows = \.currentSentence
        await bench.dictate(spoken)
        bench.clock.pass(1)
        bar.handle(.sideTapped)
        field.shows = { _ in "" }
        bench.clock.pass(1)
        #expect(bench.state == .notice(.wordsSafe(afterClosing: false)) && bench.saved?.delivered == false)
        field.shows = \.currentSentence
        bar.handle(.noticeTapped)
        bench.clock.pass(1)
        #expect(field.text == spoken)
    }

    @Test func cancelThatLosesItsPlaceHalfWayKeepsRestore() {
        field.shows = \.currentSentence
        talk(spoken)
        bar.handle(.cancelTapped)
        field.shows = { _ in "" }
        bench.clock.pass(0.8)
        #expect(bench.state == .cancelled())
        field.shows = \.currentSentence
        bar.handle(.sideTapped)
        bench.clock.pass(1)
        #expect(field.text == spoken && bench.state == .rest)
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

    @Test func wordsThatWereInsertedAreNotOfferedAgain() async {
        bench.holdRewrite()
        await bench.dictate("um see you")
        bar.handle(.hidden)
        bar.handle(.appeared(hasFullAccess: true))
        await bench.answerRewrite("Rewritten")
        bar.handle(.noticeTapped)
        #expect(field.text == "Rewritten")
        field.before = ""
        bar.handle(.hidden)
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .rest && field.text == "")
    }

    @Test func insertInAnEmptiedFieldReallyInserts() async {
        bench.preferences.mode = "raw"
        bar.handle(.modeChosen("raw"))
        talk("see you")
        bar.handle(.hidden)
        field.before = ""
        bar.handle(.appeared(hasFullAccess: true))
        bar.handle(.noticeTapped)
        #expect(field.text == "see you" && bench.state == .inserted())
    }

    // MARK: History is off

    private var offered: String? {
        bar.handle(.modeTapped)
        defer { bar.handle(.modeTapped) }
        return bar.lastText
    }

    @Test(arguments: [false, true]) func anotherFieldHasTheWordsUnderInsertLast(newKeyboard: Bool) async {
        bench.preferences.saveHistory = false
        talk("um see you")
        bar.handle(.hidden)
        if newKeyboard { bench.replaceBar() }
        (field.fieldID, field.before) = (UUID(), "")
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .rest && offered == "See you.")
        bench.voice.finish("um see you soon")
        await bench.settle()
        #expect(offered == "See you soon.")
        bar.handle(.insertLastTapped)
        #expect(field.text == "See you soon." && offered == nil)
        bar.handle(.hidden)
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.state == .rest && offered == nil)
    }

    @Test(arguments: [false, true]) func wordsAfterTheMessageWasSentAreUnderInsertLast(isPrivate: Bool) async {
        (bench.preferences.saveHistory, field.isPrivate) = (false, isPrivate)
        talk("meet me at the station")
        field.before = ""
        bar.handle(.fieldChanged)
        bench.clock.pass(0.35)
        bench.voice.finish("meet me at the station at nine")
        await bench.settle()
        #expect(field.text == "" && bench.state == .rest)
        #expect((bench.draft != nil) == !isPrivate)
        #expect(offered == "Meet me at the station at nine.")
        bar.handle(.modeTapped)
        bar.handle(.insertLastTapped)
        #expect(field.text == "Meet me at the station at nine." && offered == nil && bench.draft == nil)
    }

    /// The recognizer writes the same words with other capitals and marks at the end.
    @Test func aMessageThatWentOutWithAllTheWordsLeavesNothingToOffer() async {
        bench.preferences.saveHistory = false
        talk("meet me at nine")
        field.before = ""
        bar.handle(.fieldChanged)
        bench.clock.pass(0.35)
        bench.voice.finish("Meet me at nine.")
        await bench.settle()
        #expect(offered == nil && bench.draft == nil)
    }

    enum Back: CaseIterable { case newKeyboard, newKeyboardAndAKey, sameKeyboard, sameKeyboardAndAKey }

    @Test(arguments: Back.allCases, [false, true])
    func theLastWordsComeAfterInsertWasTapped(_ back: Back, savesHistory: Bool) async {
        bench.preferences.saveHistory = savesHistory
        talk("um meet me")
        let first = bar
        bar.handle(.hidden)
        if back == .newKeyboard || back == .newKeyboardAndAKey { bench.replaceBar() }
        bar.handle(.appeared(hasFullAccess: true))
        bar.handle(.noticeTapped)
        #expect(field.text == "Meet me.")
        let hasKey = back == .newKeyboardAndAKey || back == .sameKeyboardAndAKey
        if hasKey {
            bar.handle(.typed)
            field.before += "!"
        }
        bench.voice.finish("um meet me at nine")
        await bench.settle()
        #expect(!first.isBusy)
        if hasKey {
            #expect(field.text == "Meet me.!" && bench.state == .rest && offered == "Meet me at nine.")
            #expect((bench.draft != nil) == !savesHistory)
        } else {
            #expect(field.text == "Meet me at nine." && bench.state == .inserted())
            #expect(offered == (savesHistory ? "Meet me at nine." : nil) && bench.draft == nil)
        }
        if savesHistory {
            #expect(bench.saved?.text == "Meet me at nine." && bench.saved?.delivered == !hasKey)
        }
    }

    @Test func theLastWordsComeAfterTheInsertedOnesWereSent() async {
        bench.preferences.saveHistory = false
        talk("um meet me")
        bar.handle(.hidden)
        bench.replaceBar()
        bar.handle(.appeared(hasFullAccess: true))
        bar.handle(.noticeTapped)
        bar.handle(.fieldChanged)
        field.before = ""
        bench.voice.finish("um meet me at nine")
        await bench.settle()
        bench.clock.pass(1)
        #expect(field.text == "" && bench.state == .rest)
        #expect(offered == "Meet me at nine." && bench.draft != nil)
    }

    @Test(arguments: [false, true]) func theLastWordsComeAfterInsertLast(savesHistory: Bool) async {
        bench.preferences.saveHistory = savesHistory
        talk("um meet me")
        bar.handle(.hidden)
        (field.fieldID, field.before) = (UUID(), "")
        bar.handle(.appeared(hasFullAccess: true))
        bar.handle(.modeTapped)
        bar.handle(.insertLastTapped)
        #expect(field.text == "Meet me.")
        bench.voice.finish("um meet me at nine")
        await bench.settle()
        #expect(field.text == "Meet me." && offered == "Meet me at nine.")
        #expect((bench.draft != nil) == !savesHistory)
    }

    @Test func insertLastBeforeTheSameLastWordsLeavesNothingToOffer() async {
        bench.preferences.saveHistory = false
        talk("um meet me")
        bar.handle(.hidden)
        (field.fieldID, field.before) = (UUID(), "")
        bar.handle(.appeared(hasFullAccess: true))
        bar.handle(.modeTapped)
        bar.handle(.insertLastTapped)
        bench.voice.finish("um meet me")
        await bench.settle()
        #expect(field.text == "Meet me." && offered == nil && bench.draft == nil)
    }

    @Test func insertedWordsThatWereAllThereAreNotOfferedAgain() async {
        bench.preferences.saveHistory = false
        bench.holdRewrite()
        talk("um meet me")
        bar.handle(.hidden)
        bench.replaceBar()
        bar.handle(.appeared(hasFullAccess: true))
        bar.handle(.noticeTapped)
        bar.handle(.typed)
        field.before += "!"
        bench.voice.finish("um meet me")
        await bench.settle()
        await bench.answerRewrite("Let us meet")
        #expect(field.text == "Meet me.!" && offered == nil && bench.draft == nil)
    }

    @Test func aKilledKeyboardLeavesTheWordsToTheNext() {
        bench.preferences.saveHistory = false
        field.takesLiveWords = false
        talk("one")
        bench.clock.pass(1)
        bench.say("one two")
        bench.say("one two three")
        bench.clock.pass(1.1)
        bench.killKeyboard()
        #expect(bench.state == .rest && field.text == "")
        #expect(offered == "one two three" && bench.saved == nil)
        bar.handle(.modeTapped)
        bar.handle(.insertLastTapped)
        #expect(field.text == "one two three" && offered == nil)
        bench.killKeyboard()
        #expect(offered == nil)
    }

    @Test func aKeyboardKilledBeforeTheTextIsInTheFieldLeavesTheText() async {
        bench.preferences.saveHistory = false
        field.takesLiveWords = false
        bench.holdRewrite()
        await bench.dictate("um see you")
        bench.killKeyboard()
        #expect(offered == "See you." && field.text == "")
    }

    @Test func wordsThatAreInTheFieldLeaveNoFile() async {
        bench.preferences.saveHistory = false
        talk("um see you")
        #expect(bench.draft?.contains("um see you") == true && bench.saved == nil)
        bench.voice.last = "um see you"
        stop()
        await bench.settle()
        #expect(field.text == "See you." && bench.draft == nil)
        // Undo that stops half way takes some of them out again.
        await bench.dictate("um one. um two")
        #expect(bench.draft == nil)
        field.shows = \.currentSentence
        bar.handle(.sideTapped)
        #expect(bench.draft != nil)
    }

    @Test(arguments: [true, false]) func nothingWaitsInAFileThatHistoryHasOrNobodyMayKeep(isPrivate: Bool) {
        (bench.preferences.saveHistory, field.isPrivate) = (!isPrivate, isPrivate)
        talk("um see you")
        #expect(bench.draft == nil)
        bar.handle(.cancelTapped)
        #expect(bench.draft == nil)
    }

    @Test func wordsNobodyCameForAreDeleted() async {
        bench.drafts.kept = 0.1
        let timeIsUp = bench.drafts.save("see you", id: UUID())
        #expect(bench.draft != nil)
        await timeIsUp.value
        #expect(bench.draft == nil)
    }

    @Test func aKeyboardDeletesWhatAStoppedOneCouldNot() async throws {
        let old = #"{"id":"\#(UUID().uuidString)","text":"see you","at":\#(LinkClock.now - 61)}"#
        try FileManager.default.createDirectory(at: bench.drafts.folder.url, withIntermediateDirectories: true)
        try old.write(
            to: bench.drafts.folder.url.appending(path: LinkFolder.File.draft.rawValue), atomically: true, encoding: .utf8)
        bench.preferences.saveHistory = false
        #expect(offered == nil && bench.draft != nil)
        bar.handle(.hidden)
        bar.handle(.appeared(hasFullAccess: true))
        #expect(bench.draft == nil)
    }

    @Test func allTheWordsOfTheAppComeBeforeTheDraftOfTheSameDictation() {
        bench.preferences.saveHistory = false
        (field.takesLiveWords, bench.isAppReady) = (false, true)
        talk()
        bench.app.say("um see")
        bench.killKeyboard()
        #expect(offered == "um see")
        var isSettled = false
        bench.unclaimed = LeftWords(id: UUID(), text: "See you soon.", at: LinkClock.now) { [bench] in
            isSettled = true
            bench.unclaimed = nil
        }
        bar.handle(.modeTapped)
        #expect(bar.lastText == "See you soon." && field.text == "")
        bar.handle(.insertLastTapped)
        #expect(field.text == "See you soon." && isSettled)
        #expect(offered == nil && bench.draft == nil)
    }

    @Test func theLastWordsBeforeAKillAreInHistoryToo() {
        talk("one")
        bench.clock.pass(1)
        bench.say("one two three")
        bench.clock.pass(1.1)
        #expect(bench.saved?.heard == "one two three")
    }

    // MARK: The dictation ends by itself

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

    @Test(arguments: [true, false]) func wordsTheAppStillOwesOneFieldReachNoOther(returns: Bool) async {
        bench.isAppReady = true
        bench.tapDictate()
        bench.app.say("um for Anna")
        #expect(field.text == "um for Anna")
        bar.handle(.hidden)
        #expect(bench.app.stops == 1 && bench.app.isActive)
        let anna = field.fieldID
        (field.fieldID, field.before) = (UUID(), "")
        if returns { (field.fieldID, field.before) = (anna, "um for Anna") }
        bar.handle(.appeared(hasFullAccess: true))
        bench.app.finish("um for Anna only")
        await bench.settle()
        bench.clock.pass(1)
        #expect(bench.saved?.heard == "um for Anna only")
        #expect(field.text == (returns ? "um for Anna" : ""))
        #expect(bench.state == (returns ? .notice(.wordsSafe(afterClosing: true)) : .rest))
        if returns {
            bar.handle(.noticeTapped)
            #expect(field.text == "For Anna only.")
        }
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

    @Test(arguments: [0.1, 0.5]) func theFingerStillHoldsWhenTheKeyboardListensInsteadOfTheApp(after wait: Double) async {
        bench.isAppReady = true
        bar.handle(.talkPressed)
        bench.clock.pass(wait)
        bench.app.finish("", problem: .needsApp)
        bench.clock.pass(0.3)
        bench.say("um see you")
        #expect(bench.state == .listening(Talk(isHeld: true)))
        bar.handle(.talkMoved(40))
        #expect(bar.slide == 12)
        bar.handle(.talkReleased)
        #expect(bench.voice.stops == 1 && bench.state.isFinishing)
        bench.voice.finish("um see you")
        await bench.settle()
        #expect(field.text == "See you.")
    }

    /// Dictates through the app, up to Stop. Counts what the keyboard asks its own language model.
    private func talkThroughTheApp(_ words: String, rewrites: Rewrites) {
        bench.isAppReady = true
        bench.rewrite = {
            rewrites.count += 1
            return "keyboard: \($0)"
        }
        talk()
        bench.app.say(words)
    }
    private final class Rewrites { var count = 0 }

    @Test func whatTheAppRewroteIsNotRewrittenAgain() async {
        let rewrites = Rewrites()
        talkThroughTheApp("um see you", rewrites: rewrites)
        stop()
        var seen: [String?] = []
        field.onChange = { [bench] in seen.append(bench.saved?.text) }
        bench.app.finish("um see you soon", text: "app: see you soon", mode: "clean")
        // At once: there is nothing left to wait for.
        #expect(field.text == "app: see you soon" && bench.state == .inserted())
        #expect(!seen.isEmpty && seen.allSatisfy { $0 == "app: see you soon" })
        #expect(bench.saved?.heard == "um see you soon" && bench.saved?.delivered == true)
        await bench.settle()
        bar.handle(.sideTapped)
        #expect(field.text == "um see you soon" && rewrites.count == 0)
    }

    @Test func aModeChosenMeanwhileIsWrittenByTheKeyboard() async {
        let rewrites = Rewrites()
        talkThroughTheApp("um see you", rewrites: rewrites)
        bar.handle(.modeChosen("casual"))
        stop()
        bench.app.finish("um see you", text: "app: see you", mode: "clean")
        await bench.settle()
        #expect(field.text == "keyboard: um see you" && rewrites.count == 1)
        #expect(bench.saved?.mode == "casual")
    }

    @Test func anAppThatEndedBeforeItWroteLeavesThatToTheKeyboard() async {
        let rewrites = Rewrites()
        talkThroughTheApp("um see you", rewrites: rewrites)
        bench.app.finish("um see you", text: "", mode: "clean", problem: .interrupted)
        await bench.settle()
        #expect(field.text == "keyboard: um see you" && rewrites.count == 1)
    }

    @Test func aCallDoesNotMakeTheKeyboardRewriteWhatTheAppDid() async {
        let rewrites = Rewrites()
        talkThroughTheApp("um see you", rewrites: rewrites)
        bench.app.finish("um see you", text: "app: see you", mode: "clean", problem: .interrupted)
        await bench.settle()
        #expect(field.text == "app: see you" && rewrites.count == 0)
        #expect(bench.state == .inserted(wasInterrupted: true))
    }

    @Test func keepAsSpokenKeepsTheWordsTheAppRewrote() async {
        let rewrites = Rewrites()
        talkThroughTheApp("um see you", rewrites: rewrites)
        stop()
        bar.handle(.keepAsSpokenTapped)
        bench.app.finish("um see you", text: "app: see you", mode: "clean")
        await bench.settle()
        #expect(field.text == "um see you" && rewrites.count == 0)
    }
}
