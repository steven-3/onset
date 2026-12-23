import Foundation
import Testing
@testable import Onset

/// Staying ready: an open microphone that nobody listens to.
@MainActor @Suite(.serialized)
struct ReadyMicrophoneTests {
    let world = LinkWorld()

    @Test func soundBetweenDictationsReachesNobody() async throws {
        let app = world.launchApp()
        app.start(.app, mode: "casual")
        await world.says("first", in: app)
        await app.finish()
        #expect(world.microphone.isOpen && app.readyUntil != nil)

        let fed = world.recognizer.fed
        for _ in 0..<20 { world.microphone.say() }
        try? await Task.sleep(for: .milliseconds(80))
        #expect(world.recognizer.fed == fed && app.levels.count <= DictationSession.levelCount)

        // The next one hears only what is said from then on.
        app.start(.app, mode: "casual")
        await until("listening again") { app.phase == .starting }
        try? await Task.sleep(for: .milliseconds(50))
        #expect(world.recognizer.fed == fed)
        await world.says("second", in: app)
        await app.finish()
        #expect(world.clipboard == "casual:second")
    }

    @Test func theMicrophoneClosesWhenTheTimeIsUp() async throws {
        world.stay = .milliseconds(150)
        let app = world.launchApp()
        try await app.stayReady()
        let keyboard = world.keyboard()
        #expect(world.microphone.isOpen && keyboard.isAvailable)
        await until("closed") { !world.microphone.isOpen }
        #expect(app.readyUntil == nil && !keyboard.isAvailable)
    }

    @Test func aDictationOutlastsTheTimeThatWasLeft() async throws {
        world.stay = .milliseconds(120)
        let app = world.launchApp()
        try await app.stayReady()
        app.start(.app, mode: "casual")
        await world.says("still here", in: app)
        try? await Task.sleep(for: .milliseconds(200))
        #expect(app.phase == .listening && world.microphone.isOpen)
        await app.finish()
        #expect(world.clipboard == "casual:still here")
    }

    @Test func aPhoneCallEndsReadiness() async throws {
        let app = world.launchApp()
        try await app.stayReady()
        world.microphone.breaks(.interrupted)
        await until("noticed") { app.readyUntil == nil }
        #expect(!world.keyboard().isAvailable)
    }

    @Test func itClosesWhenAsked() async throws {
        let app = world.launchApp()
        try await app.stayReady()
        app.stopStayingReady()
        await until("closed") { !world.microphone.isOpen }
        #expect(app.readyUntil == nil)
    }

    @Test func turningItOffClosesTheMicrophoneAtOnce() async throws {
        let app = world.launchApp()
        try await app.stayReady()
        world.stay = nil
        app.readyTimeChanged()
        await until("closed", within: 2) { !world.microphone.isOpen }
        #expect(app.readyUntil == nil && !world.keyboard().isAvailable)
    }

    @Test func anotherTimeCountsFromNow() async throws {
        let app = world.launchApp()
        try await app.stayReady()
        world.stay = .seconds(600)
        app.readyTimeChanged()
        #expect(try #require(app.readyUntil).timeIntervalSinceNow > 500 && world.microphone.isOpen)
        world.stay = .milliseconds(100)
        app.readyTimeChanged()
        await until("closed", within: 5) { !world.microphone.isOpen }
    }

    @Test func aChangedTimeOpensNoMicrophoneAndEndsNoDictation() async throws {
        let app = world.launchApp()
        app.readyTimeChanged()
        try? await Task.sleep(for: .milliseconds(60))
        #expect(!world.microphone.isOpen && app.readyUntil == nil)

        app.start(.app, mode: "casual")
        await world.says("still here", in: app)
        world.stay = nil
        app.readyTimeChanged()
        try? await Task.sleep(for: .milliseconds(60))
        #expect(app.phase == .listening && world.microphone.isOpen)
        await app.finish()
        #expect(!world.microphone.isOpen && world.clipboard == "casual:still here")
    }

    @Test func turningItOffDuringTheActionButtonsDictationCountsToo() async throws {
        let app = world.launchApp()
        try await app.stayReady()
        async let toggled = app.toggle(mode: "casual")
        await world.says("quick", in: app)
        _ = await toggled
        world.stay = nil
        app.readyTimeChanged()
        await app.finish()
        #expect(!world.microphone.isOpen && app.readyUntil == nil)
    }

    @Test func turnedOffItNeverStaysOpen() async throws {
        world.stay = nil
        let app = world.launchApp()
        try await app.stayReady()
        #expect(!world.microphone.isOpen)
        app.start(.app, mode: "casual")
        await world.says("once", in: app)
        await app.finish()
        #expect(!world.microphone.isOpen)
    }

    @Test func aMicrophoneThatGaveOnlyZerosIsClosed() async throws {
        let app = world.launchApp()
        app.start(.app, mode: "casual")
        await until("open") { world.microphone.isOpen }
        for _ in 0..<8 { world.microphone.say(0) }
        await until("noticed") { app.phase == .failed(.silent) }
        #expect(!world.microphone.isOpen && app.readyUntil == nil)
    }

    /// "Stay ready" on, and off.
    @Test(arguments: [.seconds(30), nil] as [Duration?])
    func theLastPieceOfSoundBeforeStopIsHeard(_ stay: Duration?) async throws {
        (world.limits.tail, world.stay) = (.seconds(2), stay)
        let app = world.launchApp()
        app.start(.app, mode: "casual")
        await world.says("almost", in: app)
        await until("fed") { world.recognizer.fed > 0 }
        try? await Task.sleep(for: .milliseconds(30))
        let fed = world.recognizer.fed
        app.stop()
        try? await Task.sleep(for: .milliseconds(20))
        // What was said as the finger came down, delivered a moment later.
        // iOS brings it in one go, and AppMicrophone hands it on in halves.
        world.microphone.say(0.3, count: 777)
        world.microphone.say(0.3, count: 333)
        await until("done") { !app.isActive }
        #expect(world.recognizer.fed == fed + 1110)
    }

    @Test func theActionButtonLeavesTheReadyTimeAsItWas() async throws {
        let app = world.launchApp()
        try await app.stayReady()
        let until = try #require(app.readyUntil)
        try? await Task.sleep(for: .milliseconds(150))
        async let toggled = app.toggle(mode: "casual")
        await world.says("quick", in: app)
        _ = await toggled
        await app.finish()
        let after = try #require(app.readyUntil)
        #expect(abs(after.timeIntervalSince(until)) < 0.1)
    }
}
