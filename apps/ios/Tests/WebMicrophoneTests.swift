#if os(macOS)
import AppKit
import Foundation
import Network
import Testing
import WebKit
@testable import Onset

/// The page with a made-up microphone: a tone from the page's own audio graph. The real one is
/// never asked for, and nothing is heard, because the page's output is silent.
@MainActor
@Suite(.serialized)
struct WebMicrophoneTests {
    /// WebKit runs no audio for a view without a window. This one is never shown.
    private let window = NSWindow(
        contentRect: .init(x: 0, y: 0, width: 9, height: 9), styleMask: .borderless,
        backing: .buffered, defer: true)

    init() { window.isReleasedWhenClosed = false }

    private func microphone(
        hertz: Double = 440, asking: String = "", heartbeat: Duration = .milliseconds(250),
        openingBudget: Duration = .seconds(3)
    ) async throws -> WebMicrophone {
        let microphone = WebMicrophone(heartbeat: heartbeat, openingBudget: openingBudget)
        window.contentView?.addSubview(microphone.view)
        try await microphone.pretend(hertz: hertz, asking: asking)
        return microphone
    }

    private func listen(
        _ stream: AsyncThrowingStream<Samples, any Error>, for seconds: Double = 0.4
    ) async throws -> [Samples] {
        var pieces: [Samples] = []
        for try await piece in stream {
            pieces.append(piece)
            if Double(pieces.count) * 0.05 >= seconds { break }
        }
        return pieces
    }

    /// How the stream ended.
    private func ending(_ stream: AsyncThrowingStream<Samples, any Error>) async -> ListeningProblem? {
        do {
            for try await _ in stream {}
            return nil
        } catch {
            return error as? ListeningProblem
        }
    }

    private func problem(_ microphone: WebMicrophone) async -> ListeningProblem? {
        do {
            _ = try await microphone.start()
            return nil
        } catch {
            return error as? ListeningProblem
        }
    }

    private func loudness(_ sound: Samples) -> Float {
        (sound.reduce(0) { $0 + $1 * $1 } / Float(max(1, sound.count))).squareRoot()
    }

    @Test func deliversTheSoundAt16kHzInSmallPieces() async throws {
        let microphone = try await microphone()
        let pieces = try await listen(microphone.start(), for: 0.8)
        let echo = try await microphone.run("return wanted.audio.echoCancellation") as? Bool
        await microphone.stop()
        #expect(pieces.allSatisfy { $0.count == 800 })
        let sound = pieces.dropFirst().flatMap(\.self)
        #expect(abs(hertz(sound) - 440) < 3, "\(hertz(sound))")
        #expect(abs(loudness(sound) - 0.354) < 0.01, "\(loudness(sound))")
        #expect(echo == false)
    }

    @Test(arguments: [(3_000.0, true), (6_500, true), (10_000, false), (15_000, false)])
    func keepsSpeechAndDropsWhatWouldFoldIntoIt(_ hertz: Double, _ isKept: Bool) async throws {
        let microphone = try await microphone(hertz: hertz)
        let sound = try await listen(microphone.start()).dropFirst().flatMap(\.self)
        await microphone.stop()
        if isKept {
            #expect(loudness(sound) > 0.32, "\(loudness(sound))")
        } else {
            #expect(loudness(sound) < 0.002, "\(loudness(sound))")
        }
    }

    @Test func stoppingClosesTheMicrophoneAndTheNextDictationOpensIt() async throws {
        let microphone = try await microphone()
        for _ in 0..<2 {
            let stream = try await microphone.start()
            #expect(try await listen(stream).count == 8)
            #expect(try await microphone.track() == "live")
            try await microphone.run("window.last = live")
            await microphone.stop()
            #expect(try await microphone.track() == "ended")
            #expect(try await microphone.givesTheSoundBack())
            #expect(await ending(stream) == nil)
        }
        #expect(try await microphone.run("return opened.length") as? Int == 2)
    }

    @Test func theEndOfTheLastWordIsDelivered() async throws {
        let microphone = try await microphone()
        let stream = try await microphone.start()
        try await Task.sleep(for: .milliseconds(430))
        await microphone.stop()
        var counts: [Int] = []
        for try await piece in stream { counts.append(piece.count) }
        // Only the last piece may be short, and it is there.
        #expect(counts.dropLast().allSatisfy { $0 == 800 })
        #expect((1..<800).contains(counts.last ?? 0), "\(counts)")
    }

    @Test func theMicrophoneClosesWhenNobodyListensAnyMore() async throws {
        let microphone = try await microphone(heartbeat: .seconds(60))
        let stream = try await microphone.start()
        let began = ContinuousClock.now
        #expect(await ending(stream) == .interrupted)
        #expect((ContinuousClock.now - began) < .seconds(2))
        #expect(try await microphone.track() == "ended")
    }

    @Test func aPageThatFallsSilentIsNoticedAndReplaced() async throws {
        let microphone = try await microphone()
        let stream = try await microphone.start()
        _ = try await listen(stream)
        try await microphone.run("live.tap.port.onmessage = null")
        #expect(await ending(stream) == .interrupted)
        try await microphone.prepare()
        #expect(try await microphone.run("return typeof opened") as? String == "undefined")
    }

    @Test(arguments: [
        "live.tracks[0].onended()",
        "Object.defineProperty(live.tracks[0], 'muted', { value: true }); live.tracks[0].onmute()",
        "await live.context.suspend()",
    ])
    func aMicrophoneTakenAwayEndsTheRecording(_ cause: String) async throws {
        let microphone = try await microphone()
        let stream = try await microphone.start()
        _ = try await listen(stream)
        try await microphone.run(cause)
        #expect(await ending(stream) == .interrupted)
        #expect(try await microphone.track() == "ended")
    }

    @Test func aMomentOfMuteIsNotTheEnd() async throws {
        let microphone = try await microphone()
        let stream = try await microphone.start()
        try await microphone.run("live.tracks[0].onmute()")
        #expect(try await listen(stream, for: 0.8).count == 16)
        await microphone.stop()
    }

    @Test(arguments: [
        ("throw new DOMException('', 'NotAllowedError')", ListeningProblem.microphoneDenied),
        ("throw new DOMException('', 'NotReadableError')", .needsApp),
        ("await new Promise(() => {})", .needsApp),
    ])
    func aMicrophoneThatDoesNotOpenSaysWhy(_ asking: String, _ expected: ListeningProblem) async throws {
        let microphone = try await microphone(asking: asking, openingBudget: .milliseconds(700))
        #expect(await problem(microphone) == expected)
    }

    @Test func aWebViewWithoutAMicrophoneSendsTheUserToTheApp() async throws {
        let microphone = WebMicrophone()
        try await microphone.prepare()
        try await microphone.run(
            "Object.defineProperty(navigator, 'mediaDevices', { value: undefined })")
        #expect(await problem(microphone) == .needsApp)
        #expect(await problem(WebMicrophone(hasFullAccess: { false })) == .fullAccessNeeded)
    }

    @Test func aMicrophoneThatOpensAfterStopIsClosedAgain() async throws {
        let microphone = try await microphone(asking: "await new Promise(done => setTimeout(done, 300))")
        async let start = problem(microphone)
        try await Task.sleep(for: .milliseconds(100))
        try await microphone.run("window.last = live")
        await microphone.stop()
        #expect(try await !microphone.givesTheSoundBack())
        #expect(await start == nil)
        try await Task.sleep(for: .milliseconds(400))
        #expect(try await microphone.track() == "ended")
        #expect(try await microphone.givesTheSoundBack())
    }

    /// The app underneath gets its sound back when the page closes the microphone, and may not when the
    /// page is loaded anew instead.
    @Test(arguments: [0, 600])
    func leavingTheScreenGivesTheSoundBackAndKeepsThePage(_ openingTime: Int) async throws {
        let microphone = try await microphone(
            asking: "await new Promise(done => setTimeout(done, \(openingTime)))",
            // It has to see that the page is gone before the microphone opens, also on a busy Mac.
            heartbeat: .milliseconds(50))
        let start = Task { try await microphone.start() }
        if openingTime == 0 { _ = try await listen(start.value) }
        try await Task.sleep(for: .milliseconds(100))
        try await microphone.run("window.last = live")
        microphone.view.removeFromSuperview()
        try await Task.sleep(for: .milliseconds(800))
        #expect(try await microphone.track() == "ended")
        #expect(try await microphone.givesTheSoundBack())
        #expect(microphone.isReady && microphone.closing != nil)
        if openingTime > 0 { await #expect(throws: ListeningProblem.needsApp) { try await start.value } }
    }

    /// The page is asked for the microphone the moment it has loaded, and Stop may come just before.
    @Test func aStopWhileThePageLoadsLeavesNoMicrophoneOpen() async throws {
        try await WebMicrophone().prepare()
        for delay in [0, 3, 6, 10, 15, 20, 30, 40, 60] {
            let microphone = WebMicrophone()
            microphone.pretendInEveryPage()
            window.contentView?.addSubview(microphone.view)
            async let start = problem(microphone)
            try await Task.sleep(for: .milliseconds(delay))
            await microphone.stop()
            _ = await start
            try await Task.sleep(for: .milliseconds(300))
            let isOpen = try await microphone.run(
                "return !!live || opened.some(track => track.readyState === 'live')") as? Bool
            #expect(isOpen == false, "stopped after \(delay) ms")
            microphone.view.removeFromSuperview()
        }
    }

    @Test func aMicrophoneThatNeverOpensDoesNotHoldUpTheNextOne() async throws {
        let microphone = try await microphone(
            asking: "if (!window.isAsked) { window.isAsked = true; await new Promise(() => {}) }")
        async let first = problem(microphone)
        try await Task.sleep(for: .milliseconds(100))
        await microphone.stop()
        #expect(await first == nil)
        #expect(try await listen(microphone.start()).count == 8)
        await microphone.stop()
        #expect(try await microphone.track() == "ended")
    }

    @Test func aMicrophoneThatOpensSlowlyStaysOpen() async throws {
        let microphone = try await microphone(asking: "await new Promise(done => setTimeout(done, 1300))")
        #expect(try await listen(microphone.start(), for: 1.2).count == 24)
        await microphone.stop()
    }

    /// A dictation that hears nothing back would wait for ever.
    @Test func aCrashWhileOpeningIsAProblemAndNotSilence() async throws {
        let microphone = try await microphone(asking: "await new Promise(() => {})")
        async let start = problem(microphone)
        try await Task.sleep(for: .milliseconds(100))
        microphone.webViewWebContentProcessDidTerminate(microphone.view)
        #expect(await start == .needsApp)
    }

    @Test func zerosBeforeTheMicrophoneStartsAreNotCalledListening() async throws {
        let microphone = try await microphone(asking: "setTimeout(() => window.volume.gain.value = 0.5, 250)")
        try await microphone.run("window.startsAt = 0")
        let first = try await listen(microphone.start(), for: 0.05)
        await microphone.stop()
        #expect(loudness(first.flatMap(\.self)) > 0.1)
    }

    @Test func aDeadMicrophoneStillReportsItsZeros() async throws {
        let microphone = try await microphone(hertz: 0)
        let sound = try await listen(microphone.start()).flatMap(\.self)
        await microphone.stop()
        #expect(!sound.isEmpty && sound.allSatisfy { $0 == 0 })
    }

    @Test func aCrashedPageKeepsTheWordsAndIsReplaced() async throws {
        let microphone = try await microphone()
        let stream = try await microphone.start()
        _ = try await listen(stream)
        microphone.webViewWebContentProcessDidTerminate(microphone.view)
        #expect(await ending(stream) == .interrupted)
        try await microphone.pretend()
        #expect(try await listen(microphone.start()).count == 8)
        await microphone.stop()
    }

    /// iOS ends the page beside a heavy app, for real here.
    @Test func aPageThatEndsWhileIdleIsThereAgainBeforeTheNextTap() async throws {
        let microphone = WebMicrophone()
        microphone.pretendInEveryPage()
        window.contentView?.addSubview(microphone.view)
        try await microphone.prepare()
        try microphone.endPage()
        await until { microphone.endings == 1 && microphone.isReady }
        #expect(microphone.isReady)
        #expect(try await listen(microphone.start()).count == 8)
        #expect(microphone.opening.page == .ready)
        await microphone.stop()
    }

    /// Or the phone would do nothing but load pages.
    @Test func aPageThatKeepsEndingGetsARest() async throws {
        let microphone = WebMicrophone()
        window.contentView?.addSubview(microphone.view)
        try await microphone.prepare()
        try microphone.endPage()
        await until { microphone.endings == 1 && microphone.isReady }
        try microphone.endPage()
        await until { microphone.endings == 2 }
        try await Task.sleep(for: .milliseconds(200))
        #expect(!microphone.isReady)
        await until { microphone.isReady }
        #expect(microphone.isReady)
    }

    @Test func aPageThatEndsAgainAndAgainWaitsForSomebodyToAsk() async throws {
        let microphone = WebMicrophone(rests: [.zero, .milliseconds(20)])
        microphone.pretendInEveryPage()
        window.contentView?.addSubview(microphone.view)
        try await microphone.prepare()
        for ending in 1...3 {
            try microphone.endPage()
            await until { microphone.endings == ending && (microphone.isReady || ending == 3) }
        }
        try await Task.sleep(for: .milliseconds(400))
        #expect(!microphone.isReady)
        #expect(try await listen(microphone.start()).count == 8)
        await microphone.stop()
        // The keyboard is back, and with it all the tries.
        try await microphone.wake()
        try microphone.endPage()
        await until { microphone.endings == 4 && microphone.isReady }
        #expect(microphone.isReady)
    }

    @Test func aTapWhileThePageLoadsWaitsForIt() async throws {
        let microphone = WebMicrophone()
        microphone.pretendInEveryPage()
        window.contentView?.addSubview(microphone.view)
        async let loading: Void = microphone.prepare()
        await Task.yield()
        #expect(try await listen(microphone.start()).count == 8)
        #expect(microphone.opening.page == .loading)
        await microphone.stop()
        try await loading
    }

    /// The user tapped once, and that is enough.
    @Test func aPageThatEndsWhileTheMicrophoneOpensIsAskedAgain() async throws {
        let microphone = WebMicrophone()
        microphone.pretendInEveryPage(asking: "await new Promise(done => setTimeout(done, 300))")
        window.contentView?.addSubview(microphone.view)
        try await microphone.prepare()
        async let stream = microphone.start()
        try await Task.sleep(for: .milliseconds(100))
        try microphone.endPage()
        #expect(try await listen(stream).count == 8)
        #expect(microphone.endings == 1)
        await microphone.stop()
    }

    @Test func aStartSaysHowLongEachStepTook() async throws {
        let microphone = try await microphone(asking: "await new Promise(done => setTimeout(done, 200))")
        _ = try await microphone.start()
        await microphone.stop()
        let opening = microphone.opening
        let (page, outlet) = try (#require(opening.pageReady), #require(opening.outlet))
        #expect(opening.page == .ready && page < .milliseconds(100) && outlet >= page)
        #expect(try #require(opening.microphone) >= .milliseconds(200))
        #expect(opening.isOwn == false)
    }

    /// Changing a Bluetooth headset to its call profile takes a second.
    @Test(arguments: ["iPhone Microphone", "iPhone-Mikrofon", "Micro de l’iPhone", "Microfono iPhone"])
    func fromTheSecondDictationOnTheIPhonesOwnMicrophoneIsAskedFor(_ name: String) async throws {
        let microphone = try await microphone()
        try await microphone.run("""
            navigator.mediaDevices.enumerateDevices = async () => [
              { kind: "audioinput", label: "Headset", deviceId: "a" },
              { kind: "audioinput", label: name, deviceId: "b" }]
            """, ["name": name])
        _ = try await microphone.start()
        try await microphone.run("await findOwn()")
        await microphone.stop()
        func wanted() async throws -> String? {
            _ = try await microphone.start()
            await microphone.stop()
            return try await microphone.run("return window.wanted.audio.deviceId ?? ''") as? String
        }
        #expect(try await wanted() == "b")
        microphone.prefersOwn = false
        #expect(try await wanted() == "")
    }

    private func until(_ condition: () -> Bool) async {
        for _ in 0..<500 where !condition() { try? await Task.sleep(for: .milliseconds(10)) }
    }

    @Test func leavingTheScreenEndsTheRecording() async throws {
        let microphone = try await microphone()
        let stream = try await microphone.start()
        _ = try await listen(stream)
        microphone.view.removeFromSuperview()
        #expect(await ending(stream) == .interrupted)
    }

    @Test func nothingKeepsTheMicrophoneOnceTheKeyboardIsGone() async throws {
        weak var gone: WebMicrophone?
        weak var page: WKWebView?
        do {
            let microphone = try await microphone()
            _ = try await listen(microphone.start())
            (gone, page) = (microphone, microphone.view)
            microphone.view.removeFromSuperview()
        }
        for _ in 0..<100 where gone != nil || page != nil { try await Task.sleep(for: .milliseconds(20)) }
        #expect(gone == nil && page == nil)
    }

    @Test func nothingLeavesThePage() async throws {
        let visits = Visits()
        let port = try await visits.open()
        let microphone = try await microphone()
        let refused = try await microphone.run("""
            const address = "http://127.0.0.1:\(port)/"
            new Image().src = address
            navigator.sendBeacon(address, "words")
            window.open(address)
            const frame = document.createElement("iframe")
            frame.src = address
            document.documentElement.append(frame)
            location.href = address
            const answer = await fetch(address, { mode: "no-cors" }).then(() => "sent", () => "refused")
            await new Promise(done => setTimeout(done, 300))
            return answer + " " + location.host
            """) as? String
        #expect(refused == "refused \(WebMicrophonePage.host)")
        #expect(visits.count == 0)
    }

    @Test func onlyOurOwnPageMayRecordAndOnlySound() {
        func may(
            host: String = WebMicrophonePage.host, scheme: String = "https", isMainFrame: Bool = true,
            type: WKMediaCaptureType = .microphone, isWanted: Bool = true
        ) -> Bool {
            WebMicrophone.mayRecord(
                host: host, scheme: scheme, isMainFrame: isMainFrame, type: type, isWanted: isWanted)
        }
        #expect(may())
        #expect(!may(host: "example.com") && !may(scheme: "http") && !may(isMainFrame: false))
        #expect(!may(type: .camera) && !may(type: .cameraAndMicrophone) && !may(isWanted: false))
    }
}

extension WebMicrophone {
    /// Runs `script` in the page.
    @discardableResult
    func run(_ script: String, _ values: [String: Any] = [:]) async throws -> Any? {
        try await view.callAsyncJavaScript(script, arguments: values, contentWorld: .page)
    }

    /// Whether the last microphone the page opened is "live" or "ended".
    func track() async throws -> String? {
        try await run("return opened.at(-1).readyState") as? String
    }

    /// Whether the page closed the context of `last`, which is what makes WebKit give the sound up.
    func givesTheSoundBack() async throws -> Bool {
        try await run("return last.context.state") as? String == "closed"
    }

    /// Gives the page a microphone that hears a tone. `asking` runs when it is asked for.
    func pretend(hertz: Double = 440, asking: String = "", values: [String: Any] = [:]) async throws {
        try await prepare()
        try await run(Self.madeUp(asking), values.merging(["hertz": hertz]) { $1 })
    }

    /// The same in every page from now on.
    func pretendInEveryPage(asking: String = "") {
        view.configuration.userContentController.addUserScript(WKUserScript(
            source: "(() => { const hertz = 440\n\(Self.madeUp(asking)) })()",
            injectionTime: .atDocumentStart, forMainFrameOnly: true, in: .page))
    }

    /// Ends the process of the page, as iOS does when it needs the memory.
    func endPage() throws {
        kill(try #require(view.value(forKey: "_webProcessIdentifier") as? Int32), SIGKILL)
    }

    private static func madeUp(_ asking: String) -> String {
        """
            window.opened = []
            const getUserMedia = async wanted => {
              window.wanted = wanted
              const context = new AudioContext(), tone = context.createOscillator()
              const end = context.createMediaStreamDestination(), volume = context.createGain()
              window.volume = volume
              tone.frequency.value = hertz
              volume.gain.value = window.startsAt ?? 0.5
              \(asking)
              tone.connect(volume).connect(end)
              tone.start()
              await context.resume()
              window.opened.push(...end.stream.getTracks())
              return end.stream
            }
            // WebKit has no devices for a program without a microphone description, such as this one.
            Object.defineProperty(navigator, "mediaDevices", { value: { getUserMedia }, configurable: true })
        """
    }
}

/// A web server on this Mac that counts who comes by.
@MainActor
private final class Visits {
    private(set) var count = 0
    private var listener: NWListener?

    func open() async throws -> UInt16 {
        let listener = try NWListener(using: .tcp, on: .any)
        self.listener = listener
        listener.newConnectionHandler = { connection in
            connection.cancel()
            Task { @MainActor in self.count += 1 }
        }
        listener.start(queue: .main)
        while listener.port == nil || listener.port == 0 { try await Task.sleep(for: .milliseconds(10)) }
        return listener.port!.rawValue
    }
}

/// Counts how often the wave rises through zero.
private func hertz(_ sound: Samples) -> Double {
    let rises = zip(sound, sound.dropFirst()).filter { $0 < 0 && $1 >= 0 }.count
    return Double(rises) / (Double(sound.count) / 16_000)
}
#endif
