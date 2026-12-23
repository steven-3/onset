import Foundation
import Testing
@testable import Onset

/// Dictating with no keyboard: the Action Button, the control and the Live Activity.
@MainActor @Suite(.serialized)
struct ListenerTests {
    let world = LinkWorld()

    private func speaking(_ words: String, _ app: Listener) async {
        async let toggled = app.toggle(mode: "casual")
        await world.says(words, in: app)
        #expect(await toggled == .listening)
    }

    @Test func pressTalkPressLeavesTheTextOnTheClipboard() async {
        var wasOpen: Bool?
        let microphone = world.microphone
        world.glance.onShow = { wasOpen = microphone.isOpen }
        let app = world.launchApp()
        await speaking("bring a torch", app)
        await until("the Island listens") { world.glance.stages.last == .listening }
        #expect(await app.toggle(mode: "casual") == .stopped)

        #expect(world.clipboard == "casual:bring a torch")
        let kept = world.history.all()
        #expect(kept.map(\.text) == ["casual:bring a torch"])
        #expect(kept.first?.delivered == true && kept.first?.origin == .shortcut)
        #expect(wasOpen == false, "iOS ends a background recording that has no Live Activity yet")
        await until("the Island closes") { !world.glance.isShowing }
        // Finishing may be over before it is drawn.
        #expect(world.glance.stages.filter { $0 != .finishing } == [.starting, .listening, .copied])
        // The microphone is not left open for a keyboard nobody uses.
        #expect(!world.microphone.isOpen && app.readyUntil == nil)
        #expect(!world.written.contains("bring a torch"))
    }

    @Test func aRefusedBackgroundStartAsksForTheAppAndLeavesNothingRunning() async {
        world.microphone.openingFails = .failed("561015905")
        let app = world.launchApp()
        #expect(await app.toggle(mode: "casual") == .needsApp)
        #expect(!app.isActive && app.phase == .idle && !world.glance.isShowing)
        #expect(world.glance.stages == [.starting])

        // In the app, the same press works.
        world.microphone.openingFails = nil
        await speaking("now it works", app)
        await app.finish()
        #expect(world.clipboard == "casual:now it works")
    }

    @Test func aMicrophoneThatNeverOpensAsksForTheApp() async {
        world.limits.opening = 0.1
        world.microphone.opening = .seconds(2)
        let app = world.launchApp()
        #expect(await app.toggle(mode: "casual") == .needsApp)
        #expect(!app.isActive)
        await until("the Island closes") { !world.glance.isShowing }
    }

    @Test func withoutLiveActivitiesTheAppOpensInstead() async {
        world.glance.isAllowed = false
        let app = world.launchApp()
        #expect(await app.toggle(mode: "casual") == .needsApp)
        #expect(!app.isActive && !world.microphone.isOpen)
    }

    @Test func aRefusedClipboardKeepsTheTextUntilOnsetIsOpen() async {
        (world.clipboardWorks, world.savesHistory) = (false, false)
        let app = world.launchApp()
        await speaking("bring a torch", app)
        await app.finish()
        await until("the Island says so") { world.glance.stages.last == .copyFailed }
        #expect(app.outcome?.delivered == false && world.clipboard == nil)

        // iOS may end the app before the user taps.
        world.killApp()
        world.clipboardWorks = true
        let next = world.launchApp()
        #expect(next.copyAgain())
        #expect(world.clipboard == "casual:bring a torch" && next.outcome?.delivered == true)
        #expect(!next.copyAgain() && !world.written.contains("bring a torch"))
    }

    @Test func textThatNothingLeadsToAnyMoreLeavesTheSharedFolder() async {
        (world.clipboardWorks, world.savesHistory, world.timing.resultFresh) = (false, false, 0.2)
        let app = world.launchApp()
        await speaking("bring a torch", app)
        await app.finish()
        try? await Task.sleep(for: .milliseconds(300))
        // The Live Activity still offers it.
        #expect(world.glance.isShowing && world.written.contains("bring a torch"))
        await until("gone", within: 5) { !world.glance.isShowing && !world.written.contains("bring a torch") }
        #expect(!app.copyAgain())
    }

    @Test func aRefusedClipboardShowsInHistoryUntilItIsCopied() async {
        world.clipboardWorks = false
        let app = world.launchApp()
        await speaking("bring a torch", app)
        await app.finish()
        #expect(world.history.all().map(\.delivered) == [false])
        world.clipboardWorks = true
        app.copyAgain()
        #expect(world.history.all().map(\.delivered) == [true])
    }

    @Test func cancellingLeavesTheClipboardAlone() async {
        world.clipboard = "mine"
        let app = world.launchApp()
        await speaking("not this", app)
        #expect(app.cancel() == "not this")
        await until("closed") { !world.microphone.isOpen && !world.glance.isShowing }
        #expect(world.clipboard == "mine" && world.history.all().isEmpty && !app.isActive)
        #expect(!world.written.contains("not this"))
    }

    @Test(arguments: ["", "um"])
    func sayingNothingLeavesTheClipboardAlone(_ said: String) async {
        world.clipboard = "mine"
        world.limits.noWord = said.isEmpty ? 0.1 : 5
        let app = world.launchApp()
        if said.isEmpty {
            async let toggled = app.toggle(mode: "casual")
            await until("listening") {
                if world.microphone.isOpen { world.microphone.say() }
                return app.phase == .listening
            }
            _ = await toggled
            await until("it stops by itself") { !app.isActive }
        } else {
            await speaking(said, app)
            await app.finish()
        }
        await until("it says so") { world.glance.stages.last == .nothingHeard }
        #expect(world.clipboard == "mine" && world.history.all().isEmpty)
    }

    @Test func aLongSilenceEndsItAndKeepsTheWords() async {
        world.limits.silence = 0.15
        let app = world.launchApp()
        await speaking("that is all", app)
        await until("copied") { world.clipboard == "casual:that is all" }
        #expect(!world.microphone.isOpen)
    }

    @Test func aPhoneCallKeepsTheWords() async {
        let app = world.launchApp()
        await speaking("call me", app)
        world.microphone.breaks(.interrupted)
        await until("copied") { world.clipboard == "casual:call me" }
        await until("the Island says so") { world.glance.stages.last == .copied }
    }

    @Test func pressingAgainWhileTheIslandSaysCopiedStartsAnew() async {
        let app = world.launchApp()
        await speaking("one", app)
        await app.finish()
        #expect(world.glance.isShowing)
        await speaking("two", app)
        try? await Task.sleep(for: .milliseconds(200))
        #expect(world.glance.isShowing && app.isActive, "the end of the first took the second away")
        await app.finish()
        #expect(world.clipboard == "casual:two")
    }

    @Test func iOSLetsTheAppFinishAfterTheMicrophoneCloses() async {
        let app = world.launchApp()
        await speaking("bring a torch", app)
        #expect(world.awake == 0)
        await app.finish()
        #expect(world.wasAwakeWhileCleaning == true)
        await until("the time is given back") { world.awake == 0 && !world.glance.isShowing }
    }

    @Test func historyOffIsRespected() async {
        world.savesHistory = false
        let app = world.launchApp()
        await speaking("private", app)
        await app.finish()
        #expect(world.clipboard == "casual:private" && world.history.all().isEmpty)
        #expect(!world.written.contains("private"))
    }

    @Test func wordsOfAKilledAppAreInHistoryAfterwards() async {
        let app = world.launchApp()
        await speaking("nearly lost", app)
        await until("written") { world.written.contains("nearly lost") }
        world.killApp()
        _ = app
        world.launchApp()
        await until("kept") { world.history.all().map(\.heard) == ["nearly lost"] }
        await until("cleared") { !world.written.contains("nearly lost") }
    }

    /// A dictation that iOS cut short by ending the app.
    private func cutShort(_ words: String, _ purpose: DictationPurpose = .shortcut) async {
        world.launchApp().start(purpose, mode: "casual")
        await world.says(words, in: world.app!)
        await until("written") { world.written.contains(words) }
        world.killApp()
    }

    @Test func withHistoryOffTheWordsOfAKilledAppWaitUntilTheUserHasSeenThem() async {
        (world.savesHistory, world.clipboard) = (false, "mine")
        await cutShort("nearly lost")
        // The Action Button starts the app where the user does not see it, and iOS ends it again.
        await cutShort("and this")
        let app = world.launchApp()
        await app.rescue?.value
        #expect(app.rescued.map(\.result.text) == ["casual:nearly lost", "casual:and this"])
        #expect(world.history.all().isEmpty && world.clipboard == "mine")

        // Another dictation does not cost them.
        await speaking("something else", app)
        await app.finish()
        #expect(app.rescued.count == 2 && world.written.contains("nearly lost"))

        // Only what was on screen goes.
        app.dropRescued([app.rescued[0].id])
        #expect(app.rescued.map(\.result.text) == ["casual:and this"])
        app.dropRescued(app.rescued.map(\.id))
        #expect(app.rescued.isEmpty)
        #expect(!world.written.contains("nearly lost") && !world.written.contains("and this"))
        world.killApp()
        #expect(world.launchApp().rescued.isEmpty)
    }

    @Test func wordsAreOfferedInOnsetUntilTheKeyboardHasThem() async {
        world.savesHistory = false
        await cutShort("remember this", .handoff)
        let app = world.launchApp()
        await app.rescue?.value
        #expect(app.rescued.count == 1)
        let keyboard = world.keyboard()
        var text: String?
        keyboard.onFinish = { text = $0.text }
        await until("the keyboard has them") { text == "casual:remember this" }
        await until("Onset lets go") { app.rescued.isEmpty && !world.written.contains("remember this") }
    }

    enum Next: CaseIterable { case actionButton, note, actionButtonAfterARestart }

    @Test(arguments: Next.allCases) func wordsThatWaitForTheKeyboardOutliveTheNextDictation(_ next: Next) async {
        world.savesHistory = false
        var app = world.launchApp()
        app.start(.handoff, mode: "casual")
        await world.says("remember this", in: app)
        await app.finish()
        if next == .actionButtonAfterARestart {
            world.killApp()
            app = world.launchApp()
        }
        #expect(app.rescued.isEmpty && world.written.contains("remember this"))

        if next == .note {
            app.startNote(mode: "casual")
            await world.says("something else", in: app)
        } else {
            await speaking("something else", app)
        }
        #expect(app.rescued.map(\.result.text) == ["casual:remember this"])
        #expect(world.files(with: "remember this") == ["rescued.json"])
        await app.finish()
        world.killApp()
        #expect(world.launchApp().rescued.map(\.result.text) == ["casual:remember this"])
    }

    @Test func wordsTheKeyboardHasAreNotKeptForLater() async {
        world.savesHistory = false
        let app = world.launchApp()
        app.start(.handoff, mode: "casual")
        await world.says("remember this", in: app)
        await app.finish()
        // Onset does not hear that the keyboard has them.
        world.signals.delivery = .never
        let keyboard = world.keyboard()
        var text: String?
        keyboard.onFinish = { text = $0.text }
        await until("the keyboard has them") { text != nil }
        await speaking("something else", app)
        #expect(app.rescued.isEmpty)
        await app.finish()
    }

    // MARK: While the words of a killed app are cleaned

    /// The next cleaning waits for `finishCleaning`.
    private func launchWhileCleaning() -> (app: Listener, finishCleaning: () -> Void) {
        var parts = world.parts()
        let clean = parts.speech.clean
        let (gate, open) = AsyncStream<Void>.makeStream()
        var isFirst = true
        parts.speech.clean = { heard, mode in
            if isFirst {
                isFirst = false
                for await _ in gate {}
            }
            return await clean(heard, mode)
        }
        let app = Listener(parts)
        world.app = app
        return (app, { open.finish() })
    }

    @Test(arguments: [true, false]) func aSecondKillWhileCleaningCostsNothing(savesHistory: Bool) async {
        world.savesHistory = savesHistory
        await cutShort("nearly lost")
        let (app, finishCleaning) = launchWhileCleaning()
        await until("it cleans") { app.rescue != nil }
        await speaking("something else", app)
        await until("written") { world.written.contains("something else") }
        #expect(!world.files(with: "nearly lost").isEmpty)
        await app.finish()
        finishCleaning()
        await app.rescue?.value
        if savesHistory {
            #expect(world.history.all().map(\.text).sorted() == ["casual:nearly lost", "casual:something else"])
        } else {
            #expect(app.rescued.map(\.result.text) == ["casual:nearly lost"])
        }
    }

    @Test func aRescueLeavesTheResultOfTheNextDictationAlone() async {
        world.savesHistory = false
        await cutShort("nearly lost", .handoff)
        let (app, finishCleaning) = launchWhileCleaning()
        app.start(.handoff, mode: "casual")
        await world.says("something else", in: app)
        await app.finish()
        finishCleaning()
        await app.rescue?.value
        #expect(world.files(with: "something else") == ["app.json"])
        let keyboard = world.keyboard()
        var text: String?
        keyboard.onFinish = { text = $0.text }
        await until("the keyboard has them") { text == "casual:something else" }
        #expect(app.rescued.map(\.result.text) == ["casual:nearly lost"])
    }

    @Test(arguments: [true, false]) func wordsTheKeyboardTookWhileTheyWereCleanedAreNotKeptAgain(savesHistory: Bool) async {
        world.savesHistory = savesHistory
        // The keyboard shows them when iOS ends the app.
        world.launchApp().start(.handoff, mode: "casual")
        await world.says("remember this", in: world.app!)
        let keyboard = world.keyboard()
        keyboard.onWords = { _ in }
        await until("the keyboard shows them") { keyboard.words.text == "remember this" }
        world.killApp()
        let (app, finishCleaning) = launchWhileCleaning()
        var heard: String?
        keyboard.onFinish = { heard = $0.heard }
        await until("the keyboard has them") { heard == "remember this" }
        await until("Onset knows") { world.files(with: "remember this").isEmpty }
        finishCleaning()
        await app.rescue?.value
        #expect(world.history.all().isEmpty && app.rescued.isEmpty && world.files(with: "remember this").isEmpty)
    }

    @Test func withHistoryOnTheWordsOfAKilledAppAreOfferedThereAlone() async {
        await cutShort("nearly lost")
        let app = world.launchApp()
        await app.rescue?.value
        #expect(app.rescued.isEmpty && world.history.all().map(\.heard) == ["nearly lost"])
    }

    @Test func aNoteKeepsItsWordsItself() async {
        world.clipboard = "mine"
        let app = world.launchApp()
        app.startNote(mode: "casual")
        await world.says("buy lemons", in: app)
        await until("written") { world.written.contains("buy lemons") }
        await app.finish()
        #expect(app.outcome?.result.text == "casual:buy lemons" && app.isOver)
        #expect(world.clipboard == "mine" && world.history.all().isEmpty)
        #expect(!world.written.contains("buy lemons"))

        // iOS ends the app in the middle. The note has the words, so History does not get them too.
        app.startNote(mode: "casual")
        await world.says("and bread", in: app)
        await until("written") { world.written.contains("and bread") }
        world.killApp()
        world.launchApp()
        #expect(!world.written.contains("and bread"))
        try? await Task.sleep(for: .milliseconds(100))
        #expect(world.history.all().isEmpty)
    }

    @Test func theIslandGetsWordsOnlyAsOftenAsAllowed() async {
        let feed = GlanceFeed(world.glance, wordsEvery: 0.2)
        try? feed.begin(Glance(stage: .listening, since: .now))
        let start = Date()
        var count = 0
        while Date().timeIntervalSince(start) < 0.7 {
            count += 1
            feed.update(Glance(stage: .listening, words: "word \(count)", since: .now))
            try? await Task.sleep(for: .milliseconds(5))
        }
        await until("all drawn") { world.glance.wordUpdates.count >= 2 }
        #expect(world.glance.wordUpdates.count <= Int(Date().timeIntervalSince(start) / 0.2) + 1)
        // A new stage does not wait.
        feed.update(Glance(stage: .finishing, since: .now))
        await until("at once") { world.glance.stages.last == .finishing }
    }

    @Test func aLongTextShowsItsEndAndStartsAtAWord() {
        let words = (0..<200).map { "word\($0)" }
        let text = words.joined(separator: " ")
        let tail = Glance.tail(of: text)
        #expect(tail.count < 270 && text.hasSuffix(tail))
        #expect(words.contains(String(tail.prefix { $0 != " " })))
        #expect(Glance.tail(of: "short") == "short")
        // Lines stay where they are while a few more words arrive.
        #expect(Glance.tail(of: text + " more").hasPrefix(tail))
    }
}
