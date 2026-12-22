#if os(macOS)
import AVFoundation
import Foundation
@testable import Onset

/// Speech from the Mac's own voices, written to a file and never played.
nonisolated enum SpokenClip {
    @concurrent
    static func say(_ text: String, voice: String = "Samantha") async throws -> Samples {
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).wav")
        defer { try? FileManager.default.removeItem(at: file) }
        let say = Process()
        say.executableURL = URL(filePath: "/usr/bin/say")
        say.arguments = ["-v", voice, "-o", file.path, "--data-format=LEI16@16000", text]
        try say.run()
        say.waitUntilExit()
        let sound = try AVAudioFile(forReading: file)
        let buffer = AVAudioPCMBuffer(
            pcmFormat: sound.processingFormat, frameCapacity: AVAudioFrameCount(sound.length))!
        try sound.read(into: buffer)
        return buffer.samples
    }
}

/// Plays a clip as a microphone would hear it, 50 ms every 50 ms, then silence until `stop`.
final class ClipMicrophone: AudioSource {
    let clip: Samples
    private(set) var isDone = false
    private(set) var began = ContinuousClock.now
    private var player: Task<Void, Never>?
    private var sound: AsyncThrowingStream<Samples, any Error>.Continuation?

    init(_ clip: Samples) { self.clip = clip }

    func start() async throws -> AsyncThrowingStream<Samples, any Error> {
        let (stream, sound) = AsyncThrowingStream<Samples, any Error>.makeStream()
        self.sound = sound
        began = .now
        player = Task {
            for (index, start) in stride(from: 0, to: clip.count, by: 800).enumerated() {
                try? await Task.sleep(until: began + .milliseconds(50) * (index + 1), clock: .continuous)
                guard !Task.isCancelled else { return }
                sound.yield(Samples(clip[start..<min(start + 800, clip.count)]))
            }
            isDone = true
        }
        return stream
    }

    func stop() async {
        player?.cancel()
        sound?.finish()
    }
}

/// The share of words that are wrong, missing or too many.
func wordErrors(_ heard: String, against said: String) -> Double {
    func words(_ text: String) -> [String] {
        text.lowercased().replacing("’", with: "'")
            .split { !$0.isLetter && !$0.isNumber && $0 != "'" }.map(String.init)
    }
    let (heard, said) = (words(heard), words(said))
    var row = Array(0...heard.count)
    for (index, word) in said.enumerated() {
        var corner = row[0]
        row[0] = index + 1
        for (column, other) in heard.enumerated() {
            let change = corner + (word == other ? 0 : 1)
            corner = row[column + 1]
            row[column + 1] = min(change, corner + 1, row[column] + 1)
        }
    }
    return Double(row.last ?? 0) / Double(max(1, said.count))
}
#endif
