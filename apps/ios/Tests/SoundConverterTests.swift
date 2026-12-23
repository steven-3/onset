import AVFoundation
import Testing
@testable import Onset

struct SoundConverterTests {
    /// What the microphones of an iPhone deliver, cut into pieces like theirs.
    @Test(arguments: [(48_000.0, 1), (44_100, 2), (24_000, 1), (16_000, 1)])
    func anyMicrophoneBecomes16kHzMono(_ rate: Double, _ channels: Int) throws {
        let format = try #require(AVAudioFormat(
            standardFormatWithSampleRate: rate, channels: AVAudioChannelCount(channels)))
        let converter = try #require(SoundConverter(from: format, to: .samples))
        var sound = Samples(), frame = 0
        for _ in 0..<20 {
            let piece = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 2_401))
            piece.frameLength = 2_401
            for index in 0..<2_401 {
                for channel in 0..<channels {
                    piece.floatChannelData![channel][index] = 0.5 * sin(2 * .pi * 440 * Float(Double(frame) / rate))
                }
                frame += 1
            }
            if let result = converter.convert(piece) { sound += result.samples }
        }
        #expect(abs(Double(sound.count) - Double(frame) / rate * 16_000) < 100)
        // One wave without a gap where two pieces meet.
        let steps = zip(sound.dropFirst(200), sound.dropFirst(201)).map { abs($0 - $1) }
        let steepest: Float = 0.5 * 2 * .pi * 440 / 16_000
        #expect(try #require(steps.max()) < steepest * 1.1)
        #expect(try #require(sound.dropFirst(200).max()) > 0.45)
    }
}
