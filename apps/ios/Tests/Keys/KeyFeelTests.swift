import AVFAudio
import Foundation
import Testing
@testable import Onset

@Suite struct KeyFeelTests {
    @Test func everyKeyFeelsLikeALetterAndSpaceSofter() {
        for feel in KeyFeel.allCases {
            let letter = feel.tap(.character), space = feel.tap(.space)
            for press in KeyPress.allCases where ![.space, .cursor].contains(press) { #expect(feel.tap(press) == letter) }
            #expect(space.strength < letter.strength)
            #expect(space.sharpness == letter.sharpness)
            #expect((0...1).contains(letter.strength))
        }
    }

    @Test func aLouderClickIsTheSameSoundLouder() throws {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let (plain, louder) = (folder.appending(path: "plain.caf"), folder.appending(path: "louder.caf"))
        let format = try #require(AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 44_100, channels: 1, interleaved: true))
        try {
            let file = try AVAudioFile(forWriting: plain, settings: format.settings)
            let sound = try #require(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 197))
            sound.frameLength = 197
            for frame in 0..<197 { sound.floatChannelData![0][frame] = frame == 40 ? 0.9 : 0.375 * sin(Float(frame)) }
            try file.write(from: sound)
        }()
        try LouderSound.write(plain, to: louder, gain: KeyFeel.clickGain)
        let read = { (url: URL) in
            let file = try AVAudioFile(forReading: url)
            let sound = try #require(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 400))
            try file.read(into: sound)
            return Array(UnsafeBufferPointer(start: sound.floatChannelData![0], count: Int(sound.frameLength)))
        }
        let (before, after) = (try read(plain), try read(louder))
        #expect(before.count == 197 && after.count == 197)
        // The loudest moment stops at full scale instead of turning over.
        for (a, b) in zip(before, after) { #expect(abs(min(1, a * KeyFeel.clickGain) - b) < 0.001) }
    }
}
