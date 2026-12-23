import Foundation
import Testing
@testable import Onset

struct LoudnessMeterTests {
    private func gain(_ decibels: Float) -> Float { pow(10, decibels / 20) }

    /// Three syllables a second at this loudness, over the noise of a room.
    private func talk(_ seconds: Double, _ decibels: Float, room: Float = -62) -> Samples {
        var seed: UInt64 = 7
        return (0..<Int(seconds * 16_000)).map { place in
            seed = seed &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            let noise = Float(Int64(bitPattern: seed) >> 40) / Float(1 << 23) * gain(room) * 1.7
            let time = Float(place) / 16_000
            let syllable = pow(max(0, sin(2 * .pi * 3 * time)), 2)
            return noise + 1.9 * gain(decibels) * syllable * sin(2 * .pi * 180 * time)
        }
    }

    @Test(arguments: [Float(-24), -34, -44])
    func everyVoiceUsesTheWholeHeight(_ decibels: Float) {
        var meter = LoudnessMeter()
        let levels = meter.levels(of: talk(4, decibels)).suffix(40)
        #expect(levels.max()! > 0.75 && levels.min()! < 0.1)
        let steps = zip(levels, levels.dropFirst()).map { abs($0 - $1) }
        #expect(steps.reduce(0, +) / Float(steps.count) > 0.12)
    }

    @Test func theRoomAloneDrawsNothing() {
        var meter = LoudnessMeter()
        #expect(meter.levels(of: talk(5, -120, room: -52)).allSatisfy { $0 < 0.05 })
    }

    @Test func aQuietVoiceAfterALoudOneRisesAgain() {
        var meter = LoudnessMeter()
        _ = meter.levels(of: talk(2, -18))
        let quiet = meter.levels(of: talk(6, -36))
        #expect(quiet.prefix(10).max()! < quiet.suffix(20).max()! && quiet.suffix(20).max()! > 0.7)
    }

    @Test func oneLevelForEveryPieceHoweverTheSoundIsCut() {
        let sound = talk(1, -30)
        var (whole, cut) = (LoudnessMeter(), LoudnessMeter())
        let levels = whole.levels(of: sound)
        var parts: [Float] = []
        for start in stride(from: 0, to: sound.count, by: 333) {
            parts += cut.levels(of: Samples(sound[start..<min(start + 333, sound.count)]))
        }
        #expect(levels.count == 20 && parts == levels)
    }
}
