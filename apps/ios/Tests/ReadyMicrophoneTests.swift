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

    /// In the three tests below nothing is awaited after the sound was made, so all of it is still on
    /// its way when the next step comes, as on a phone too busy to keep up. Each loudness is one
    /// piece of made-up sound.
    @Test func soundStillOnItsWayFromBetweenReachesNobody() async throws {
        let ready = ReadyMicrophone(tail: .milliseconds(50)) { [world] in world.microphone }
        try await ready.stayReady(for: .seconds(30))
        for _ in 0..<20 { world.microphone.say(0.9) }
        let next = ready.forOneDictation()
        world.microphone.say(0.1)
        world.microphone.say(0.2)
        let sound = try await next.start()
        world.microphone.say(0.3)
        #expect(await heard(sound, until: 0.3) == [0.1, 0.2, 0.3])
    }

    @Test func aDictationThatStartsRightAfterAnotherHearsNothingOfIt() async throws {
        let ready = ReadyMicrophone(tail: .milliseconds(50)) { [world] in world.microphone }
        ready.stay = { .seconds(30) }
        let first = ready.forOneDictation()
        let ofTheFirst = try await first.start()
        for _ in 0..<20 { world.microphone.say(0.9) }
        let second = ready.forOneDictation()
        world.microphone.say(0.1)
        let stopping = Task { await first.stop() }
        let ofTheSecond = try await second.start()
        world.microphone.say(0.2)
        #expect(await heard(ofTheSecond, until: 0.2) == [0.1, 0.2])
        await stopping.value
        #expect(await heard(ofTheFirst) == Array(repeating: 0.9, count: 20))
        #expect(world.microphone.isOpen)
    }

    @Test func soundStillOnItsWayIsNotTakenForTheLastWords() async throws {
        let ready = ReadyMicrophone(tail: .seconds(5)) { [world] in world.microphone }
        ready.stay = { .seconds(30) }
        let dictation = ready.forOneDictation()
        let sound = try await dictation.start()
        world.microphone.say(0.1)
        await until("some sound") { world.microphone.isOpen }
        for _ in 0..<20 { world.microphone.say(0.2) }
        let stopping = Task { await dictation.stop() }
        try await Task.sleep(for: .milliseconds(50))
        world.microphone.say(0.3)
        await stopping.value
        world.microphone.say(0.9)
        #expect(await heard(sound) == [0.1] + Array(repeating: 0.2, count: 20) + [0.3])
    }

    /// The loudness of each piece, up to the one named or the end. Gives up on sound that never comes.
    private func heard(_ sound: AsyncThrowingStream<Samples, any Error>, until last: Float? = nil) async -> [Float] {
        var pieces: [Float] = []
        await DictationSession.within(.seconds(5)) {
            do {
                for try await samples in sound {
                    pieces.append(samples[0])
                    if samples[0] == last { break }
                }
            } catch {}
        }
        return pieces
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
