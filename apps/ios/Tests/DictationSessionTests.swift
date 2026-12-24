import Foundation
import Testing
@testable import Onset

final class FakeMicrophone: AudioSource {
    var opening: Duration = .zero
    var openingFails: ListeningProblem?
    var closing: Duration = .zero
    var stopHangs = false
    private(set) var isOpen = false
    private var sound: AsyncThrowingStream<Samples, any Error>.Continuation?

    func start() async throws -> AsyncThrowingStream<Samples, any Error> {
        try? await Task.sleep(for: opening)
        if let openingFails { throw openingFails }
        isOpen = true
        let (stream, sound) = AsyncThrowingStream<Samples, any Error>.makeStream()
        self.sound = sound
        return stream
    }
    func say(_ level: Float = 0.2, count: Int = 1600) { sound?.yield(Samples(repeating: level, count: count)) }
    func breaks(_ problem: ListeningProblem?) { sound?.finish(throwing: problem) }
    func stop() async {
        try? await Task.sleep(for: closing)
        isOpen = false
        if stopHangs { await hang() }
        sound?.finish()
    }
}

final class FakeRecognizer: Recognizer {
    var starting: Duration = .zero
    /// Holds the start until the test lets it go on, however slow the Mac is.
    var startIsHeld = false
    var startFails: ListeningProblem?
    var final: String? = ""
    var finishHangs = false
    private(set) var fed = 0
    private(set) var sound = Samples()
    private var words: AsyncThrowingStream<HeardWords, any Error>.Continuation?

    func start(language: Locale, hints: [String]) async throws -> AsyncThrowingStream<HeardWords, any Error> {
        if starting > .zero { try? await Task.sleep(for: starting) }
        while startIsHeld { try? await Task.sleep(for: .milliseconds(5)) }
        if let startFails { throw startFails }
        let (stream, words) = AsyncThrowingStream<HeardWords, any Error>.makeStream()
        self.words = words
        return stream
    }
    func hears(_ text: String) { words?.yield(HeardWords(open: text)) }
    func breaks() { words?.finish(throwing: ListeningProblem.speechUnavailable) }
    func feed(_ samples: Samples) async {
        fed += samples.count
        sound += samples
    }
    func finish() async throws -> String {
        if finishHangs { await hang() }
        guard let final else { throw ListeningProblem.speechUnavailable }
        return final
    }
    private(set) var isCancelled = false
    func cancel() async { isCancelled = true }
}

/// Never answers, and does not listen to cancellation either.
private func hang() async {
    await withUnsafeContinuation { (_: UnsafeContinuation<Void, Never>) in }
}

@MainActor
struct DictationSessionTests {
    let microphone = FakeMicrophone()
    let recognizer = FakeRecognizer()
    let session: DictationSession
    let box = Box()

    final class Box { var results: [DictationResult] = [] }

    init() {
        let (microphone, recognizer) = (microphone, recognizer)
        session = DictationSession(.init(
            source: { microphone }, recognizer: { recognizer },
            clean: { heard, mode in "\(mode):\(heard)" },
            finishBudget: .milliseconds(80), silenceBudget: 0.5, longest: 60, tail: .milliseconds(250)))
        let box = box
        session.onFinish = { box.results.append($0) }
    }

    private func until(_ what: String, _ condition: () -> Bool) async {
        for _ in 0..<400 where !condition() { try? await Task.sleep(for: .milliseconds(5)) }
        #expect(condition(), "\(what)")
    }

    private func listening(_ words: String? = nil) async {
        session.start(mode: "casual")
        await until("listening") {
            // Whoever talks before the microphone is open is not heard, and says it again.
            if session.phase == .starting { microphone.say() }
            return session.phase == .listening
        }
        if let words {
            recognizer.hears(words)
            await until("the words show") { session.words.text == words }
        }
    }

    @Test func endsWithTheRecognizersLastWordsCleaned() async {
        await listening("see you")
        recognizer.final = "see you soon"
        session.stop()
        await until("done") { !box.results.isEmpty }
        #expect(box.results == [DictationResult(
            heard: "see you soon", text: "casual:see you soon", mode: "casual", seconds: Double(recognizer.fed) / 16_000)])
        #expect(session.phase == .idle && !microphone.isOpen)
        #expect(recognizer.fed >= 1600)
    }

    /// Apple's recognizer drops what is much quieter than the words before it.
    @Test func aVoiceThatTrailsOffReachesTheRecognizerLouder() async {
        await listening("see you")
        let spoken = recognizer.fed
        for _ in 0..<10 { microphone.say(0.01) }
        await until("fed") { recognizer.fed >= spoken + 16_000 }
        session.stop()
        await until("done") { !box.results.isEmpty }
        #expect(recognizer.sound.last ?? 0 > 0.05)
        // The waveform shows how loud it was.
        #expect(session.levels.last ?? 1 < 0.2)
    }

    /// Whoever lets go in the middle of the last word is heard to its end.
    @Test func aWordThatIsStillSpokenAtStopIsHeard() async {
        await listening("see you")
        try? await Task.sleep(for: .milliseconds(30))
        let fed = recognizer.fed
        session.stop()
        microphone.say(count: 800)
        try? await Task.sleep(for: .milliseconds(50))
        #expect(microphone.isOpen && session.phase == .finishing)
        microphone.say(count: 800)
        // Two pieces without a voice, and it is over.
        for _ in 0..<2 { microphone.say(0.0001, count: 800) }
        let quiet = ContinuousClock.now
        await until("closed") { !microphone.isOpen }
        #expect(ContinuousClock.now - quiet < .milliseconds(150))
        await until("done") { !box.results.isEmpty }
        #expect(recognizer.fed == fed + 3200)
    }

    @Test func aStopAfterTheLastWordClosesTheMicrophoneAtOnce() async {
        await listening("see you")
        for _ in 0..<2 { microphone.say(0.0001, count: 800) }
        try? await Task.sleep(for: .milliseconds(30))
        let stopped = ContinuousClock.now
        session.stop()
        await until("closed") { !microphone.isOpen }
        #expect(ContinuousClock.now - stopped < .milliseconds(100))
    }

    /// Somebody else in the room keeps talking.
    @Test func theMicrophoneClosesInTimeHoweverMuchIsSaid() async {
        await listening("see you")
        let stopped = ContinuousClock.now
        session.stop()
        while microphone.isOpen, ContinuousClock.now - stopped < .seconds(2) {
            microphone.say(count: 800)
            try? await Task.sleep(for: .milliseconds(20))
        }
        #expect(ContinuousClock.now - stopped < .milliseconds(450))
    }

    @Test func cancellingDuringTheLastWordLeavesTheNextDictationAlone() async {
        await listening("first")
        session.stop()
        try? await Task.sleep(for: .milliseconds(20))
        session.cancel()
        await listening("second")
        try? await Task.sleep(for: .milliseconds(350))
        #expect(microphone.isOpen && session.phase == .listening && box.results.isEmpty)
    }

    @Test func wordsSurviveARecognizerThatFailsAtTheEnd() async {
        await listening("see you")
        recognizer.final = nil
        session.stop()
        await until("done") { !box.results.isEmpty }
        #expect(box.results.first?.heard == "see you")
    }

    @Test func wordsSurviveARecognizerAndAMicrophoneThatHang() async {
        await listening("see you")
        (recognizer.finishHangs, microphone.stopHangs) = (true, true)
        session.stop()
        await until("done") { !box.results.isEmpty }
        #expect(box.results.first?.heard == "see you")
        #expect(!session.isActive)
    }

    @Test func aPhoneCallEndsTheDictationAndKeepsItsWords() async {
        await listening("see you")
        recognizer.final = "see you"
        microphone.breaks(.interrupted)
        await until("done") { !box.results.isEmpty }
        #expect(box.results.first?.text == "casual:see you")
        #expect(box.results.first?.problem == .interrupted)
    }

    @Test func aRecognizerThatBreaksMidwayKeepsItsWords() async {
        await listening("see you")
        recognizer.final = nil
        recognizer.breaks()
        await until("done") { !box.results.isEmpty }
        #expect(box.results.first?.heard == "see you")
        #expect(!microphone.isOpen)
    }

    @Test func anOpenMicrophoneThatDeliversNothingIsNoticed() async {
        session.start(mode: "casual")
        await until("the microphone opens") { microphone.isOpen }
        for _ in 0..<8 { microphone.say(0) }
        await until("noticed") { session.phase == .failed(.silent) }
        #expect(!microphone.isOpen)
    }

    @Test func aMicrophoneThatMayNotOpenSaysWhy() async {
        microphone.openingFails = .microphoneDenied
        session.start(mode: "casual")
        await until("said") { session.phase == .failed(.microphoneDenied) }
    }

    @Test func stoppingWhileTheMicrophoneOpensClosesIt() async {
        microphone.opening = .milliseconds(60)
        session.start(mode: "casual")
        session.stop()
        await until("done") { !session.isActive }
        try? await Task.sleep(for: .milliseconds(120))
        #expect(!microphone.isOpen)
        #expect(session.phase == .idle)
    }

    /// The user waits for the microphone alone.
    @Test func aRecognizerThatStartsSlowlyHoldsUpNothingAndHearsAllInOrder() async {
        recognizer.startIsHeld = true
        session.start(mode: "casual")
        await until("the microphone opens") { microphone.isOpen }
        #expect(session.recognizerReady == nil)
        for step in 1...4 { microphone.say(Float(step) / 5, count: 800) }
        await until("listening") { session.phase == .listening && recognizer.fed == 3200 }
        #expect(session.recognizerReady == nil)
        recognizer.startIsHeld = false
        await until("the recognizer is ready") { session.recognizerReady != nil }
        microphone.say(0.9, count: 800)
        await until("fed") { recognizer.fed == 4000 }
        let steps = stride(from: 799, to: 4000, by: 800).map { recognizer.sound[$0] }
        #expect(steps.count == 5 && zip(steps, steps.dropFirst()).allSatisfy { $0 < $1 }, "\(steps)")
        recognizer.final = "all of it"
        session.stop()
        await until("done") { !box.results.isEmpty }
        #expect(box.results.first?.heard == "all of it")
    }

    /// Stop comes before the recognizer is there. What was said counts.
    @Test func stoppingBeforeTheRecognizerIsReadyLosesNoWord() async {
        recognizer.starting = .milliseconds(60)
        recognizer.final = "yes"
        await listening()
        session.stop()
        await until("done") { !box.results.isEmpty }
        #expect(box.results.first?.heard == "yes" && box.results.first?.problem == nil)
    }

    @Test(arguments: [Duration.zero, .milliseconds(60)])
    func aRecognizerThatDoesNotStartEndsTheDictation(_ after: Duration) async {
        (recognizer.starting, recognizer.startFails, recognizer.final) = (after, .languageUnavailable, nil)
        session.start(mode: "casual")
        await until("said") { session.phase == .failed(.languageUnavailable) }
        await until("closed") { !microphone.isOpen }
        #expect(box.results.map(\.problem) == [.languageUnavailable] && !session.isActive)
    }

    @Test func cancellingWhileBothOpenClosesBoth() async {
        (microphone.opening, recognizer.starting) = (.milliseconds(60), .milliseconds(90))
        session.start(mode: "casual")
        try? await Task.sleep(for: .milliseconds(20))
        session.cancel()
        #expect(session.phase == .idle && !session.isActive)
        await until("the recognizer is let go") { recognizer.isCancelled }
        try? await Task.sleep(for: .milliseconds(160))
        await until("closed") { !microphone.isOpen }
        #expect(box.results.isEmpty)
        (microphone.opening, recognizer.starting) = (.zero, .zero)
        await listening("again")
    }

    /// Nothing was heard, so there is no last word to wait for.
    @Test func stoppingWhileBothOpenEndsAtOnce() async {
        (microphone.opening, recognizer.finishHangs) = (.milliseconds(30), true)
        let (microphone, recognizer) = (microphone, recognizer)
        let session = DictationSession(.init(
            source: { microphone }, recognizer: { recognizer }, clean: { heard, _ in heard },
            finishBudget: .seconds(20)))
        session.start(mode: "casual")
        try? await Task.sleep(for: .milliseconds(10))
        session.stop()
        await until("done") { !session.isActive }
        await until("the recognizer is let go") { recognizer.isCancelled }
        #expect(session.phase == .idle)
    }

    @Test func whatTheEndNeedsIsLoadedOnceTheMicrophoneIsHeard() async {
        var loads = 0
        let (microphone, recognizer) = (microphone, recognizer)
        let session = DictationSession(.init(
            source: { microphone }, recognizer: { recognizer }, clean: { heard, _ in heard },
            onSound: { loads += 1 }))
        session.start(mode: "casual")
        await until("the microphone opens") { microphone.isOpen }
        #expect(loads == 0)
        for _ in 0..<3 { microphone.say() }
        await until("heard") { recognizer.fed == 4800 }
        #expect(loads == 1)
        session.cancel()
    }

    @Test func cancellingDeliversNothingAndReturnsTheWords() async {
        await listening("not this")
        #expect(session.cancel() == "not this")
        await until("closed") { !microphone.isOpen }
        #expect(box.results.isEmpty && session.phase == .idle)
    }

    @Test func aNewDictationIsNotTouchedByTheOneBefore() async {
        microphone.closing = .milliseconds(30)
        await listening("first")
        session.cancel()
        await listening("second")
        try? await Task.sleep(for: .milliseconds(60))
        #expect(microphone.isOpen)
        recognizer.final = "second"
        session.stop()
        await until("done") { !box.results.isEmpty }
        #expect(box.results.map(\.heard) == ["second"])
    }
}
