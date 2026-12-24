import AVFAudio
import Foundation
import Testing
@testable import Onset

@Suite struct KeyFeelTests {
    @Test(arguments: [KeyFeel.strengths.lowerBound, KeyFeel.strength, KeyFeel.strengths.upperBound])
    func everyKeyFeelsLikeALetterAndSpaceSofter(_ strength: Float) {
        let letter = KeyFeel.tap(.character, strength: strength), space = KeyFeel.tap(.space, strength: strength)
        for press in KeyPress.allCases where ![.space, .cursor].contains(press) {
            #expect(KeyFeel.tap(press, strength: strength) == letter)
        }
        #expect(letter.strength == strength)
        #expect(space.strength < letter.strength && space.strength > 0)
        #expect(space.sharpness == letter.sharpness)
    }

    @Test func theStrengthSomebodyChoseIsKept() throws {
        let name = UUID().uuidString, store = try #require(UserDefaults(suiteName: name))
        defer { store.removePersistentDomain(forName: name) }
        let preferences = Preferences(store)
        #expect(preferences.tapStrength == KeyFeel.strength)
        preferences.tapStrength = 0.22
        #expect(Preferences(store).tapStrength == 0.22)
        #expect(preferences.clickLevel == KeyFeel.clickLevel)
        preferences.clickLevel = 9
        #expect(Preferences(store).clickLevel == 9)
    }

    @Test func everyStepOfTheClickIsALittleLouderAndNoneLouderThanTheFile() {
        let gains = KeyFeel.clickLevels.map(KeyFeel.gain)
        #expect(zip(gains, gains.dropFirst()).allSatisfy { (1.1...1.13).contains($1 / $0) })
        #expect(gains.last == 1)
        #expect((0.18...0.45).contains(KeyFeel.gain(level: KeyFeel.clickLevel)))
    }

    @Test func aScaledClickIsTheSameSound() throws {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let (plain, scaled) = (folder.appending(path: "plain.caf"), folder.appending(path: "scaled.caf"))
        let format = try #require(AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 44_100, channels: 1, interleaved: true))
        try {
            let file = try AVAudioFile(forWriting: plain, settings: format.settings)
            let sound = try #require(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 197))
            sound.frameLength = 197
            for frame in 0..<197 { sound.floatChannelData![0][frame] = 0.375 * sin(Float(frame)) }
            try file.write(from: sound)
        }()
        let read = { (url: URL) in
            let file = try AVAudioFile(forReading: url)
            let sound = try #require(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 400))
            try file.read(into: sound)
            return Array(UnsafeBufferPointer(start: sound.floatChannelData![0], count: Int(sound.frameLength)))
        }
        try ScaledSound.write(plain, to: scaled, gain: 0.25)
        let (before, after) = (try read(plain), try read(scaled))
        #expect(before.count == 197 && after.count == 197)
        for (a, b) in zip(before, after) { #expect(abs(a * 0.25 - b) < 0.001) }
        // Again over the same file, as when somebody moves the slider back.
        try ScaledSound.write(plain, to: scaled, gain: 0.5)
        #expect(try read(scaled).count == 197)
    }
}
