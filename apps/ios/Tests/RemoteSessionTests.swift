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
        #expect(results.all.map(\.text) == ["casual:see you at eight"])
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

    @Test func wordsOutliveBothProcesses() async throws {
        _ = try await readyApp()
        var keyboard: RemoteSession? = world.keyboard()
        keyboard?.start(mode: "casual")
        await world.says("remember this", in: keyboard!)
        await until("written") { world.written.contains("remember this") }
        keyboard = nil
        world.killApp()

        world.launchApp()
        await until("kept") { world.history.all().first?.heard == "remember this" }
        #expect(world.history.all().map(\.delivered) == [false])
        let next = world.keyboard()
        let results = collect(next)
        await until("offered") { results.all.map(\.text) == ["casual:remember this"] }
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

        let next = world.keyboard()
        let results = collect(next)
        await until("delivered") { !results.all.isEmpty }
        #expect(results.all.map(\.text) == ["casual:half a thought"])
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
