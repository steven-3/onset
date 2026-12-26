import Foundation
import Testing
@testable import Onset

/// The keyboard's end and the app's end against each other.
@MainActor @Suite(.serialized)
struct RemoteSessionTests {
    let world = LinkWorld()

    private final class Results { var all: [DictationResult] = [] }

    private func collect(_ keyboard: RemoteSession) -> Results {
        let results = Results()
        keyboard.onFinish = { results.all.append($0) }
        return results
    }

    private func readyApp() async throws -> Listener {
        let app = world.launchApp()
        try await app.stayReady()
        return app
    }

    @Test(arguments: TestSignals.Delivery.allCases)
    func aDictationInTheAppReachesTheKeyboardOnceHoweverSignalsArrive(_ delivery: TestSignals.Delivery) async throws {
        let app = try await readyApp()
        let keyboard = world.keyboard()
        let results = collect(keyboard)
        var live: [String] = []
        keyboard.onWords = { live.append($0) }
        #expect(keyboard.isAvailable)

        // With no signal at all the app never hears of it, which the next test covers.
        world.signals.delivery = delivery == .never ? .atOnce : delivery
        keyboard.start(mode: "casual")
        #expect(keyboard.phase == .starting && keyboard.isActive)
        await until("the app starts") { app.isActive }
        if delivery == .never { world.signals.delivery = .never }

        await world.says("see", in: keyboard)
        await world.says("see you", in: keyboard)
        #expect(live == ["see", "see you"])
        await until("levels") { keyboard.levels.contains { $0 > 0.5 } && keyboard.seconds > 0 }

        if delivery == .never { world.signals.delivery = .atOnce }
        world.recognizer.final = "see you soon"
        keyboard.stop()
        #expect(keyboard.phase == .finishing)
        await until("the result") { !results.all.isEmpty }
        try? await Task.sleep(for: .milliseconds(200))
        #expect(results.all.map(\.text) == ["casual:see you soon"])
        #expect(results.all.first?.heard == "see you soon" && results.all.first?.problem == nil)
        #expect(keyboard.phase == .idle && !keyboard.isActive)
        // The keyboard has the words now: the app keeps no second copy, and is ready again.
        await until("the app lets go") { world.history.all().isEmpty && !world.written.contains("see you") }
        #expect(!app.isActive && world.microphone.isOpen && keyboard.isAvailable)
    }

    @Test func anAppThatIsNotReadyIsNotAskedToListen() async {
        world.launchApp()
        let keyboard = world.keyboard()
        let results = collect(keyboard)
        #expect(!keyboard.isAvailable)
        keyboard.start(mode: "casual")
        await until("it says so") { !results.all.isEmpty }
        #expect(keyboard.phase == .failed(.needsApp) && results.all.first?.problem == .needsApp)
        #expect(!world.microphone.isOpen)
        keyboard.dismiss()
        #expect(keyboard.phase == .idle)
    }

    /// iOS held the keyboard up for longer than the app has to answer, and the app did answer.
    @Test func aDictationFirstSeenLateGoesOn() throws {
        let launch = UUID()
        try world.folder.write(Beat(launch: launch, at: LinkClock.now, isReady: true), to: .appPulse)
        let keyboard = world.keyboard()
        keyboard.start(mode: "casual")
        let id = try #require(world.folder.read(KeyboardNote.self, from: .keyboard)?.requests.last).dictation
        // Nothing of the keyboard runs while this waits.
        Thread.sleep(forTimeInterval: world.timing.answerWithin + 0.1)
        let dictation = SharedDictation(id: id, mode: "casual", purpose: .keyboard, stage: .listening, settled: "see you")
        try world.folder.write(AppNote(launch: launch, revision: 1, dictation: dictation), to: .app)
        try world.folder.write(Beat(launch: launch, at: LinkClock.now, revision: 1), to: .appPulse)
        keyboard.look()
        #expect(keyboard.isActive && keyboard.phase == .listening && keyboard.words.text == "see you")
        #expect(world.folder.read(KeyboardNote.self, from: .keyboard)?.requests.contains { $0.ask == .cancel } == false)
        keyboard.cancel()
    }

    @Test func aStartThatArrivesTooLateOpensNoMicrophone() async throws {
        let app = try await readyApp()
        var began = 0
        app.onRunningChange = { began += 1 }
        let keyboard = world.keyboard()
        let results = collect(keyboard)
        // iOS holds the app still, and the keyboard gives up.
        world.signals.delivery = .never
        keyboard.start(mode: "casual")
        await until("given up") { !results.all.isEmpty }
        #expect(keyboard.phase == .failed(.needsApp))
        world.signals.delivery = .atOnce
        world.signals.post(.keyboardWrote)
        try? await Task.sleep(for: .milliseconds(100))
        #expect(began == 0 && !app.isActive)
    }

    @Test func aStartFromBeforeTheAppWasOpenedDoesNothing() async throws {
        world.signals.delivery = .never
        _ = try await readyApp()
        let keyboard = world.keyboard()
        keyboard.start(mode: "casual")
        world.killApp()
        world.signals.delivery = .atOnce
        let app = world.launchApp()
        world.signals.post(.keyboardWrote)
        try? await Task.sleep(for: .milliseconds(60))
        #expect(!app.isActive)
    }

    @Test func aKilledAppIsNoticedAndItsLastWordsAreDeliveredOnce() async throws {
        _ = try await readyApp()
        let keyboard = world.keyboard()
        let results = collect(keyboard)
        keyboard.start(mode: "casual")
        await world.says("see you at eight", in: keyboard)
        let killed = Date()
        world.killApp()
        await until("the words arrive") { !results.all.isEmpty }
        #expect(Date().timeIntervalSince(killed) < world.timing.deadAfter + 1)
        #expect(results.all.map(\.heard) == ["see you at eight"])
        #expect(results.all.first?.text == "", "the app did not get to write it, so the keyboard does")
        #expect(results.all.first?.problem == .interrupted && keyboard.phase == .idle)
        #expect(!keyboard.isAvailable)

        // The next launch neither keeps a second copy nor offers the words again.
        world.launchApp()
        let next = world.keyboard()
        let later = collect(next)
        try? await Task.sleep(for: .milliseconds(100))
        #expect(world.history.all().isEmpty && later.all.isEmpty && !next.isActive)
        #expect(!world.written.contains("see you at eight"))
    }

    @Test func wordsOfAHandoffOutliveBothProcesses() async {
        let app = world.launchApp()
        app.start(.handoff, mode: "casual")
        var keyboard: RemoteSession? = world.keyboard()
        await world.says("remember this", in: keyboard!)
        await until("written") { world.written.contains("remember this") }
        keyboard = nil
        world.killApp()

        world.launchApp()
        #expect(world.history.all().map(\.heard) == ["remember this"], "at once, as spoken")
        await until("cleaned") { world.history.all().first?.text == "casual:remember this" }
        #expect(world.history.all().map(\.delivered) == [false])
        let next = world.keyboard()
        let results = collect(next)
        await until("offered") { results.all.map(\.text) == ["casual:remember this"] }
    }

    @Test func wordsOfAnAppThatDiedLongAgoAreNotTypedIntoWhateverIsOpenNow() async {
        (world.timing.deadAfter, world.timing.resultFresh) = (0.1, 0.2)
        world.launchApp().start(.handoff, mode: "casual")
        await world.says("old news", in: world.app!)
        await until("written") { world.written.contains("old news") }
        world.killApp()
        try? await Task.sleep(for: .milliseconds(300))

        world.launchApp()
        let keyboard = world.keyboard()
        let results = collect(keyboard)
        await until("kept") { world.history.all().map(\.heard) == ["old news"] }
        await until("cleared") { !world.written.contains("old news") }
        try? await Task.sleep(for: .milliseconds(60))
        #expect(results.all.isEmpty && !keyboard.isActive)
    }

    @Test func aKilledKeyboardLeavesNoOpenDictationAndLosesNoWords() async throws {
        let app = try await readyApp()
        var keyboard: RemoteSession? = world.keyboard()
        keyboard?.start(mode: "casual")
        await world.says("half a thought", in: keyboard!)
        await until("the app knows its keyboard") { world.written.contains("half a thought") }
        keyboard = nil
        await until("the app stops listening") { !app.isActive }
        #expect(world.history.all().map(\.heard) == ["half a thought"])
        #expect(world.history.all().first?.delivered == false)

        // They belonged to a field that no later keyboard can recognize.
        let next = world.keyboard()
        let results = collect(next)
        try? await Task.sleep(for: .milliseconds(150))
        #expect(results.all.isEmpty && !next.isActive)
        #expect(world.history.all().map(\.heard) == ["half a thought"])
    }

    @Test(arguments: [true, false])
    func theNextKeyboardCanAskForTheWordsOfAKilledOne(appLives: Bool) async throws {
        world.savesHistory = false
        let app = try await readyApp()
        var keyboard: RemoteSession? = world.keyboard()
        keyboard?.start(mode: "casual")
        await world.says("half a thought", in: keyboard!)
        await until("the app knows its keyboard") { world.written.contains("half a thought") }
        #expect(keyboard?.unclaimed == nil)
        keyboard = nil
        await until("the app stops listening") { !app.isActive }

        let next = world.keyboard()
        let results = collect(next)
        #expect(next.unclaimed?.text == "casual:half a thought" && results.all.isEmpty)
        if !appLives {
            app.stopStayingReady()
            world.killApp()
            try? await Task.sleep(for: .seconds(world.timing.deadAfter + 0.1))
        }
        next.unclaimed?.settle()
        #expect(next.unclaimed == nil)
        await until("nobody keeps them") { !world.written.contains("half a thought") }
        #expect(results.all.isEmpty && world.keyboard().unclaimed == nil)
    }

    /// The bar shows a dictation by listening to its words.
    private func show(_ keyboard: RemoteSession) -> Results {
        keyboard.onWords = { _ in }
        return collect(keyboard)
    }

    @Test(arguments: [true, false])
    func aStoppedDictationIsNoOtherKeyboards(startedByTheKeyboard: Bool) async throws {
        world.recognizer.finishHangs = true
        let app = try await readyApp()
        // Another one waits behind: its field is in another app.
        let behind = world.keyboard()
        let first = world.keyboard()
        if !startedByTheKeyboard { app.start(.handoff, mode: "casual") }
        await until("followed") { startedByTheKeyboard || first.isActive && behind.isActive }
        let results = show(first)
        if startedByTheKeyboard { first.start(mode: "casual") }
        await world.says("for Anna", in: first)
        first.stop()
        behind.look()
        let next = world.keyboard()
        #expect(!behind.isActive && !next.isActive)
        let others = [collect(behind), collect(next)]
        await until("the result") { results.all.map(\.heard) == ["for Anna"] }
        try? await Task.sleep(for: .milliseconds(100))
        #expect(others.allSatisfy { $0.all.isEmpty })
    }

    @Test func aHandoffThatOneKeyboardShowedIsNoOthersAfterItsEnd() async {
        let app = world.launchApp()
        app.start(.handoff, mode: "casual")
        var first: RemoteSession? = world.keyboard()
        _ = show(first!)
        await world.says("for Anna", in: first!)
        // iOS ends that keyboard without a word.
        first = nil
        await until("the app stops listening") { !app.isActive }
        let results = collect(world.keyboard())
        try? await Task.sleep(for: .milliseconds(150))
        #expect(results.all.isEmpty && world.history.all().map(\.heard) == ["for Anna"])
    }

    @Test func aKeyboardBehindTheOthersGetsNoOldWords() async {
        world.timing.resultFresh = 0.3
        let app = world.launchApp()
        let behind = world.keyboard()
        app.start(.handoff, mode: "casual")
        await world.says("old news", in: app)
        await app.finish()
        await until("it has the result") { !behind.isActive && behind.words.text == "old news" }
        // Its requests, and what they say about old dictations, are long gone.
        try? await Task.sleep(for: .milliseconds(350))
        world.folder.remove(.keyboard)
        let results = collect(behind)
        try? await Task.sleep(for: .milliseconds(100))
        #expect(results.all.isEmpty)
        #expect(world.history.all().map(\.heard) == ["old news"])
    }

    // MARK: The handoff, with the keyboard behind the app

    @Test func theAppListensOnWhenTheKeyboardBehindItFallsAsleep() async {
        let app = world.launchApp()
        // Still awake, or even still on screen, when the first signals come.
        var keyboard: RemoteSession? = world.keyboard()
        _ = collect(keyboard!)
        app.start(.handoff, mode: "casual")
        await world.says("on my way", in: app)
        await until("the keyboard follows") { keyboard?.words.text == "on my way" }
        keyboard = nil
        try? await Task.sleep(for: .seconds(world.timing.keyboardGoneAfter + 0.4))
        #expect(app.phase == .listening)
        await world.says("on my way home", in: app)

        // It comes back, and shows the words. When it goes then, the dictation ends.
        keyboard = world.keyboard()
        _ = show(keyboard!)
        await until("the words are there") { keyboard?.words.text == "on my way home" }
        try? await Task.sleep(for: .milliseconds(200))
        #expect(app.phase == .listening)
        keyboard = nil
        await until("the app stops") { !app.isActive }
        #expect(world.history.all().map(\.heard) == ["on my way home"])
    }

    // MARK: No words stay behind

    @Test(arguments: [false, true])
    func wordsNobodyCameForLeaveTheSharedFolder(afterARelaunch: Bool) async {
        // The words have to outlast the relaunch, which a busy Mac can hold up for some hundred milliseconds.
        (world.savesHistory, world.timing.resultFresh) = (false, afterARelaunch ? 2 : 0.3)
        var app: Listener? = world.launchApp()
        app?.start(.handoff, mode: "casual")
        await world.says("private", in: app!)
        await app?.finish()
        #expect(world.written.contains("private"))
        if afterARelaunch {
            app = nil
            world.killApp()
            try? await Task.sleep(for: .milliseconds(100))
            world.launchApp()
            #expect(world.written.contains("private"))
        }
        await until("gone", within: 6) { !world.written.contains("private") }
    }

    @Test func aKeyboardClearsWhatASleepingAppCannot() async {
        (world.savesHistory, world.timing.resultFresh) = (false, 0.3)
        var app: Listener? = world.launchApp()
        app?.start(.handoff, mode: "casual")
        await world.says("private", in: app!)
        await app?.finish()
        app = nil
        world.killApp()
        try? await Task.sleep(for: .seconds(world.timing.deadAfter + 0.1))
        #expect(world.written.contains("private"))
        _ = world.keyboard()
        #expect(!world.written.contains("private"))
    }

    @Test(arguments: [true, false])
    func aKeyboardThatWakesLateDoesNotTakeTheWordsOutOfHistory(itShowedThem: Bool) async {
        world.timing.resultFresh = 0.3
        let app = world.launchApp()
        // From here on the keyboard moves only when it gets a signal.
        world.timing.beat = 60
        let keyboard = world.keyboard()
        app.start(.handoff, mode: "casual")
        await world.says("on my way", in: app)
        await until("followed") {
            keyboard.look()
            return keyboard.words.text == "on my way"
        }
        let results = itShowedThem ? show(keyboard) : Results()
        world.signals.delivery = .never
        world.recognizer.final = "on my way home"
        await app.finish()
        await until("the app let go") { !world.written.contains("on my way") }

        world.signals.delivery = .atOnce
        keyboard.look()
        if !itShowedThem { keyboard.onFinish = { results.all.append($0) } }
        try? await Task.sleep(for: .milliseconds(150))
        #expect(!keyboard.isActive && results.all.allSatisfy { $0.heard.isEmpty })
        #expect(world.history.all().map(\.heard) == ["on my way home"])
    }

    @Test func cancellingHandsBackTheWordsAndKeepsNothing() async throws {
        let app = try await readyApp()
        let keyboard = world.keyboard()
        let results = collect(keyboard)
        keyboard.start(mode: "casual")
        await world.says("not this", in: keyboard)
        #expect(keyboard.cancel() == "not this")
        #expect(keyboard.phase == .idle && !keyboard.isActive)
        await until("the app stops") { !app.isActive }
        await until("forgotten") { !world.written.contains("not this") }
        #expect(results.all.isEmpty && world.history.all().isEmpty)
        await until("ready for the next one") { keyboard.isAvailable && world.microphone.isOpen }
    }

    @Test func theKeyboardFollowsADictationThatBeganInTheApp() async {
        let app = world.launchApp()
        app.start(.handoff, mode: "professional")
        await world.says("on my way", in: app)
        await until("written") { world.written.contains("on my way") }

        let keyboard = world.keyboard()
        let results = collect(keyboard)
        #expect(keyboard.isActive && keyboard.phase == .listening)
        #expect(keyboard.words.text == "on my way" && keyboard.mode == "professional")
        await world.says("on my way home", in: keyboard)
        keyboard.stop()
        await until("the result") { results.all.map(\.text) == ["professional:on my way home"] }
        await until("the app knows") { app.outcome?.delivered == true }
    }

    @Test func aHandoffThatEndedOnTheWayIsDeliveredOnReturn() async {
        let app = world.launchApp()
        // Created before, and asleep behind the app.
        let keyboard = world.keyboard()
        world.signals.delivery = .never
        app.start(.handoff, mode: "casual")
        await world.says("on my way", in: app)
        await app.finish()
        #expect(world.history.all().map(\.delivered) == [false])
        let results = collect(keyboard)
        keyboard.look()
        await until("the result") { results.all.map(\.text) == ["casual:on my way"] }
        keyboard.look()
        #expect(results.all.count == 1)
    }

    @Test func wordsFromLongAgoAreNotTypedIntoWhateverIsOpenNow() async {
        world.timing.resultFresh = 0.1
        let app = world.launchApp()
        app.start(.handoff, mode: "casual")
        await world.says("old news", in: app)
        await app.finish()
        try? await Task.sleep(for: .milliseconds(150))
        let keyboard = world.keyboard()
        let results = collect(keyboard)
        try? await Task.sleep(for: .milliseconds(60))
        #expect(results.all.isEmpty)
        #expect(world.history.all().map(\.heard) == ["old news"])
    }

    @Test func twoKeyboardsInOneProcessDeliverOnce() async throws {
        _ = try await readyApp()
        let behind = world.keyboard()
        let front = world.keyboard()
        let (first, second) = (collect(behind), collect(front))
        front.start(mode: "casual")
        await world.says("once", in: front)
        front.stop()
        await until("delivered") { !(first.all + second.all).isEmpty }
        try? await Task.sleep(for: .milliseconds(100))
        #expect((first.all + second.all).map(\.heard) == ["once"])
    }

    @Test func anAppThatNeverAnswersStopStillYieldsTheWordsShown() async throws {
        _ = try await readyApp()
        let keyboard = world.keyboard()
        let results = collect(keyboard)
        keyboard.start(mode: "casual")
        await world.says("anyone there", in: keyboard)
        world.signals.delivery = .never
        keyboard.stop()
        await until("delivered") { !results.all.isEmpty }
        #expect(results.all.map(\.heard) == ["anyone there"])
    }

    @Test func aProblemInTheAppIsNamedInTheKeyboard() async throws {
        let app = try await readyApp()
        app.stopStayingReady()
        await until("closed") { !world.microphone.isOpen }
        #expect(!world.keyboard().isAvailable)

        world.microphone.openingFails = .microphoneDenied
        app.start(.handoff, mode: "casual")
        await until("failed") { !app.isActive }
        let keyboard = world.keyboard()
        let results = collect(keyboard)
        await until("named") { results.all.first?.problem == .microphoneDenied }
        #expect(keyboard.phase == .failed(.microphoneDenied))
    }

    @Test(arguments: [
        ListeningProblem.microphoneDenied, .fullAccessNeeded, .needsApp, .silent, .interrupted,
        .languageUnavailable, .speechUnavailable, .failed("why"),
    ])
    func everyProblemSurvivesTheTrip(_ problem: ListeningProblem) throws {
        let sent = try JSONEncoder().encode(SharedProblem(problem))
        #expect(try JSONDecoder().decode(SharedProblem.self, from: sent).problem == problem)
    }

    @Test func darwinSignalsReachThisProcess() async {
        let signals = DarwinSignals()
        var heard = 0
        var ear: AnyObject? = signals.listen(for: .appWrote) { heard += 1 }
        signals.post(.appWrote)
        await until("heard") { heard == 1 }
        _ = ear
        ear = nil
        signals.post(.appWrote)
        try? await Task.sleep(for: .milliseconds(50))
        #expect(heard == 1)
    }
}
