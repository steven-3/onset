#if DEBUG
import Foundation

/// `-stage handoff` and `-stage island` show a dictation with made-up sound and words, for
/// pictures. Nothing is recorded, kept or copied.
enum OutsideStage: String {
    case handoff, island

    static var asked: OutsideStage? {
        UserDefaults.standard.string(forKey: "stage").flatMap(OutsideStage.init)
    }

    var speech: DictationSession.Parts {
        let words = switch self {
        case .handoff:
            "Hi Priya, thanks for the floor plan. I had a look last night and I think the kitchen island is"
        case .island:
            "Remind everyone to bring a torch, and tell Sam he’s driving the second car"
        }
        return DictationSession.Parts(
            source: { StageMicrophone() }, recognizer: { StageRecognizer(words) }, clean: { heard, _ in heard })
    }

    func show(_ routes: OutsideRoutes) {
        switch self {
        case .handoff: routes.handle(OutsideLink.listen(mode: nil).url)
        case .island: Task { _ = await routes.listener.toggle(mode: "clean") }
        }
    }
}

private final class StageMicrophone: AudioSource {
    private var talking: Task<Void, Never>?

    func start() async throws -> AsyncThrowingStream<Samples, any Error> {
        let (sound, samples) = AsyncThrowingStream<Samples, any Error>.makeStream()
        talking = Task {
            var step = 0.0
            while !Task.isCancelled {
                step += 1
                let loudness = abs(sin(step * 0.31) * sin(step * 0.083)) * 0.28 + 0.002
                samples.yield(Samples(repeating: Float(loudness), count: 800))
                try? await Task.sleep(for: .milliseconds(50))
            }
            samples.finish()
        }
        return sound
    }

    func stop() async { talking?.cancel() }
}

private final class StageRecognizer: Recognizer {
    private let words: [Substring]
    private var talking: Task<Void, Never>?

    init(_ text: String) { words = text.split(separator: " ") }

    func start(language: Locale, hints: [String]) async throws -> AsyncThrowingStream<HeardWords, any Error> {
        let (heard, next) = AsyncThrowingStream<HeardWords, any Error>.makeStream()
        talking = Task { [words] in
            for count in 1...words.count {
                try? await Task.sleep(for: .milliseconds(180))
                guard !Task.isCancelled else { return }
                let settled = words.prefix(max(0, count - 4)).joined(separator: " ")
                let open = words.prefix(count).suffix(4).joined(separator: " ")
                next.yield(HeardWords(settled: settled.isEmpty ? "" : settled + " ", open: open))
            }
        }
        return heard
    }

    func feed(_ samples: Samples) async {}
    func finish() async throws -> HeardWords { HeardWords(settled: words.joined(separator: " ")) }
    func cancel() async { talking?.cancel() }
}
#endif
