import Foundation
#if canImport(UIKit)
import UIKit
#endif

// Stand-ins for the parts other branches build, so this one compiles. Delete this file when
// `WebMicrophone`, `AppleRecognizer`, `Cleaner` and `RemoteSession` are there.

final class WebMicrophone: AudioSource {
    #if canImport(UIKit)
    let view = UIView()
    #endif
    init() {}
    func prepare() async throws {}
    func start() async throws -> AsyncThrowingStream<Samples, any Error> { throw ListeningProblem.needsApp }
    func stop() async {}
}

final class AppleRecognizer: Recognizer {
    init() {}
    func start(language: Locale, hints: [String]) async throws -> AsyncThrowingStream<HeardWords, any Error> {
        AsyncThrowingStream { $0.finish() }
    }
    func feed(_ samples: Samples) async {}
    func finish() async throws -> String { "" }
    func cancel() async {}
}

final class Cleaner {
    init() {}
    func clean(_ heard: String, mode: String) async -> String { heard }
}

final class RemoteSession: Dictating {
    init() {}
    var isAvailable: Bool { false }
    var phase: DictationSession.Phase { .idle }
    var words: HeardWords { HeardWords() }
    var levels: [Float] { [] }
    var seconds: Double { 0 }
    var isActive: Bool { false }
    var onWords: ((String) -> Void)?
    var onFinish: ((DictationResult) -> Void)?
    func start(mode: String) {}
    func stop() {}
    func cancel() -> String { "" }
    func dismiss() {}
}
