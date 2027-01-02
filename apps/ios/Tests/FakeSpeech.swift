import Foundation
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
    func mark() -> Bool { sound?.mark() == true }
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
    func finish() async throws -> HeardWords {
        if finishHangs { await hang() }
        guard let final else { throw ListeningProblem.speechUnavailable }
        return HeardWords(settled: final)
    }
    private(set) var isCancelled = false
    func cancel() async { isCancelled = true }
}

/// Never answers, and does not listen to cancellation either.
private func hang() async {
    await withUnsafeContinuation { (_: UnsafeContinuation<Void, Never>) in }
}
