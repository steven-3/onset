import Foundation
import Testing
@testable import Onset

/// A quiet ending has to reach the recognizer about as loud as the rest. The sound here is a made-up
/// voice: syllables of a buzz with short gaps, over a little room noise.
nonisolated struct LevelerTests {
    private func voice(_ seconds: Double, _ decibels: Float) -> Samples {
        let peak = pow(10, decibels / 20) * 2
        return (0..<Int(seconds * 16_000)).map { index in
            let time = Float(index) / 16_000
            let syllable = max(0, sin(2 * .pi * 4 * time))
            return peak * syllable * sin(2 * .pi * 180 * time)
        }
    }

    private func room(_ seconds: Double, _ decibels: Float = -75) -> Samples {
        var random = SystemRandomNumberGenerator()
        let peak = pow(10, decibels / 20) * Float(3).squareRoot()
        return (0..<Int(seconds * 16_000)).map { _ in Float.random(in: -peak...peak, using: &random) }
    }

    private func mix(_ sound: Samples, _ noise: Samples) -> Samples { zip(sound, noise).map { $0 + $1 } }

    private func decibels(_ sound: some Collection<Float>) -> Float {
        10 * log10(sound.reduce(0) { $0 + $1 * $1 } / Float(max(1, sound.count)) + 1e-12)
    }

    private func leveled(_ sound: Samples, in piece: Int = 800) -> Samples {
        var leveler = Leveler()
        return stride(from: 0, to: sound.count, by: piece).flatMap {
            leveler.level(Samples(sound[$0..<min($0 + piece, sound.count)]))
        }
    }

    /// 25 dB below the rest the recognizer drops words. 10 dB below it does not.
    @Test(arguments: [800, 1110, 333])
    func aVoiceThatTrailsOffIsLifted(_ piece: Int) {
        let sound = mix(voice(3, -23) + voice(2, -48), room(5))
        let result = leveled(sound, in: piece)
        #expect(result.count == sound.count)
        let (before, after) = (decibels(result[16_000..<48_000]), decibels(result[56_000...]))
        #expect(before - after < 11, "\(before) \(after)")
    }

    @Test func aQuietDictationThatTrailsOffFurtherIsLiftedToo() {
        let result = leveled(mix(voice(3, -43) + voice(2, -60), room(5, -85)))
        #expect(decibels(result[16_000..<48_000]) - decibels(result[56_000...]) < 11)
    }

    @Test func aLoudVoiceStaysAsItIs() {
        let sound = voice(2, -12)
        let result = leveled(sound)
        #expect(abs(decibels(result) - decibels(sound)) < 2)
        #expect(result.allSatisfy { abs($0) <= 1 })
    }

    /// Louder noise is how invented words begin.
    @Test(arguments: [-80, -60, -50] as [Float])
    func aRoomWithoutAVoiceIsNotLifted(_ loudness: Float) {
        let sound = room(5, loudness)
        #expect(leveled(sound) == sound)
    }

    /// A car. Otherwise every dictation in it would wait at Stop for a word that is never over.
    @Test func aLoudRoomIsNotAVoice() {
        var leveler = Leveler()
        _ = leveler.level(room(4, -40))
        #expect(!leveler.hearsVoice)
        _ = leveler.level(mix(voice(0.3, -20), room(0.3, -40)))
        #expect(leveler.hearsVoice)
        _ = leveler.level(room(0.2, -40))
        #expect(!leveler.hearsVoice)
    }

    @Test func aPauseIsNotLiftedAnyFurther() {
        let sound = mix(voice(2, -23) + Samples(repeating: 0, count: 48_000), room(5))
        let result = leveled(sound)
        #expect(decibels(result[64_000...]) - decibels(sound[64_000...]) < Leveler.mostLift + 1)
        // It does not creep up while nobody talks.
        #expect(abs(decibels(result[40_000..<48_000]) - decibels(result[72_000...])) < 1)
    }

    /// After a quiet word a loud one comes at once, and must not turn into a square wave.
    @Test func aLoudWordAfterAQuietOneIsNotBroken() {
        let sound = mix(voice(2, -48) + voice(1, -15), room(3))
        let result = leveled(sound)
        let broken = result[32_000...].filter { abs($0) >= 1 }.count
        #expect(broken < 160, "\(broken)")
    }

    @Test func somebodyElseIsNotLiftedAndTheUserIsAgainAfterThem() {
        let (user, other, pause) = (voice(2, -23), voice(2, -40), Samples(repeating: 0, count: 8_000))
        var leveler = Leveler()
        _ = leveler.level(user)
        leveler.holdBack()
        #expect(abs(decibels(leveler.level(other)[16_000...]) - decibels(other)) < 1)
        _ = leveler.level(pause)
        #expect(decibels(leveler.level(other)[16_000...]) > decibels(other) + 10)
        leveler.holdBack()
        _ = leveler.level(user)
        #expect(decibels(leveler.level(other)[16_000...]) > decibels(other) + 10)
    }
}
