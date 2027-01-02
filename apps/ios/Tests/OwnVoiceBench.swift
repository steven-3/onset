#if os(macOS)
import AVFoundation
import Foundation
import Testing
@testable import Onset

/// Recordings through the real recognizer without and with "Write only my voice", as fast as they
/// go. By hand: scripts/ios-own-voice/README.md says how. The words go to a file and not to the log.
@Suite(.serialized, .enabled(if: ProcessInfo.processInfo.environment["OWN_VOICE_CLIPS"] != nil))
struct OwnVoiceBench {
    private struct Clip: Decodable {
        var wav: String
        /// Dictations of the user alone, from before.
        var enroll: [String]
    }
    private struct Result: Encodable {
        var wav: String
        var before: String
        var after: String
        /// What the last look after Stop took.
        var ms: Double
        var prints: Int
        var learns: Bool
        var others: [[Int]]
    }

    private static func read(_ path: String) throws -> Samples {
        let file = try AVAudioFile(forReading: URL(filePath: path))
        let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length))!
        try file.read(into: buffer)
        return buffer.samples
    }

    private static func pieces(_ sound: Samples) -> [Samples] {
        stride(from: 0, to: sound.count, by: 800).map { Samples(sound[$0..<min($0 + 800, sound.count)]) }
    }

    private static func recognizer() async throws -> AppleRecognizer {
        let recognizer = AppleRecognizer()
        _ = try await recognizer.start(language: Locale(identifier: "en-US"), hints: [])
        return recognizer
    }

    private static func without(_ sound: Samples) async throws -> String {
        let recognizer = try await recognizer()
        var leveler = Leveler()
        for piece in pieces(sound) { await recognizer.feed(leveler.level(piece)) }
        return try await recognizer.finish().text
    }

    private static func with(_ sound: Samples, _ known: [Voiceprint]) async throws -> Result {
        let recognizer = try await recognizer()
        let listener = VoiceListener(known: known, load: { TestModel.load() })
        var leveler = Leveler()
        for piece in pieces(sound) {
            if await listener.hear(piece)?.othersTalkNow == true { leveler.holdBack() }
            await recognizer.feed(leveler.level(piece))
        }
        let heard = try await recognizer.finish()
        let began = ContinuousClock.now
        let verdict = await listener.finish(by: .now + .milliseconds(150))
        let took = (ContinuousClock.now - began) / .milliseconds(1)
        return Result(
            wav: "", before: "", after: verdict.words(heard).text, ms: took, prints: known.count,
            learns: await listener.onlyVoice() != nil, others: verdict.others.map { [$0.lowerBound, $0.upperBound] })
    }

    @Test func clips() async throws {
        let environment = ProcessInfo.processInfo.environment
        let clips = try JSONDecoder().decode(
            [Clip].self, from: Data(contentsOf: URL(filePath: try #require(environment["OWN_VOICE_CLIPS"]))))
        let results = try #require(environment["OWN_VOICE_RESULTS"])
        FileManager.default.createFile(atPath: results, contents: nil)
        let file = try #require(FileHandle(forWritingAtPath: results))
        var learned: [String: Voiceprint?] = [:]
        for clip in clips {
            for path in clip.enroll where learned[path] == nil {
                let alone = VoiceListener(known: [], load: { TestModel.load() })
                _ = await alone.hear(try Self.read(path))
                learned[path] = .some(await alone.onlyVoice())
            }
            let sound = try Self.read(clip.wav) + Samples(repeating: 0, count: 3_200)
            var result = try await Self.with(sound, clip.enroll.compactMap { learned[$0] ?? nil })
            (result.wav, result.before) = (clip.wav, try await Self.without(sound))
            file.write(try JSONEncoder().encode(result) + Data("\n".utf8))
        }
    }
}
#endif
