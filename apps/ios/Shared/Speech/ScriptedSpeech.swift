#if DEBUG
import Foundation

/// What a made-up dictation says. Start the app with `-speech_script "Um, can we meet at two?"`.
struct SpeechScript: Equatable {
    var text: String
    var wordsPerSecond = 3.0

    private static let key = "speech_script"

    static var current: SpeechScript? { current(in: .standard, shared: AppGroup.defaults) }

    /// The keyboard has no launch arguments of its own. The app calls this when it starts, and the
    /// keyboard follows the same script until the app starts without one.
    static func share(from own: UserDefaults = .standard, with shared: UserDefaults = AppGroup.defaults) {
        shared.set(launched(own), forKey: key)
    }

    static func current(in own: UserDefaults, shared: UserDefaults) -> SpeechScript? {
        (launched(own) ?? shared.string(forKey: key)).map { SpeechScript(text: $0) }
    }

    private static func launched(_ defaults: UserDefaults) -> String? {
        defaults.volatileDomain(forName: UserDefaults.argumentDomain)[key] as? String
    }
}

/// Opens at once and hears a voice that rises and falls with every syllable. Always the same one,
/// so that two screenshots show the same waveform.
final class ScriptedMicrophone: AudioSource {
    private var voice: Task<Void, Never>?
    private var sound: AsyncThrowingStream<Samples, any Error>.Continuation?

    func start() async throws -> AsyncThrowingStream<Samples, any Error> {
        await stop()
        let (stream, sound) = AsyncThrowingStream<Samples, any Error>.makeStream()
        self.sound = sound
        voice = Task {
            var piece = 0
            while !Task.isCancelled {
                sound.yield(Self.piece(piece))
                piece += 1
                try? await Task.sleep(for: .milliseconds(50))
            }
        }
        return stream
    }

    func stop() async {
        voice?.cancel()
        sound?.finish()
        (voice, sound) = (nil, nil)
    }

    func mark() -> Bool { sound?.mark() == true }

    private static func piece(_ index: Int) -> Samples {
        (0..<800).map { offset in
            let time = Float(index * 800 + offset) / 16_000
            let syllable = abs(sin(.pi * 2.1 * time)) * (0.55 + 0.45 * sin(1.3 * time + sin(2.9 * time)))
            return 0.3 * syllable * sin(2 * .pi * 180 * time)
        }
    }
}

/// Hears the words of a script at the pace of the sound it is fed.
final class ScriptedRecognizer: Recognizer {
    private let script: SpeechScript
    private var words: AsyncThrowingStream<HeardWords, any Error>.Continuation?
    private var heard = HeardWords()
    private var samples = 0

    init(_ script: SpeechScript) { self.script = script }

    func start(language: Locale, hints: [String]) async throws -> AsyncThrowingStream<HeardWords, any Error> {
        let (stream, words) = AsyncThrowingStream<HeardWords, any Error>.makeStream()
        self.words = words
        return stream
    }

    func feed(_ sound: Samples) async {
        samples += sound.count
        let count = Int(Double(samples) / 16_000 * script.wordsPerSecond)
        let said = script.text.split(separator: " ").prefix(count)
        // A sentence settles when the next one begins.
        let settled = said.dropLast().lastIndex { $0.last.map(".?!".contains) == true }.map { $0 + 1 } ?? 0
        let next = HeardWords(
            settled: said.prefix(settled).joined(separator: " "),
            open: (settled > 0 ? " " : "") + said.dropFirst(settled).joined(separator: " "))
        guard next != heard, !said.isEmpty else { return }
        heard = next
        words?.yield(next)
    }

    func finish() async throws -> String {
        words?.finish()
        return heard.text
    }

    func cancel() async { words?.finish() }
}
#endif
