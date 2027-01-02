import Accelerate
import Foundation

/// How a voice is made, which tells a whisper from somebody far away. The model takes a user who
/// whispers for another person.
nonisolated enum VoiceSound {
    /// The share of steps of 30 ms in which the sound repeats the way vocal cords make it.
    static func voicedShare(_ sound: [Float]) -> Float {
        let window = 640, longest = 229
        let power = frames(sound[...])
        let least = VoiceScan.loudHalf(power) / 10
        var steps = 0, voiced = 0
        for frame in stride(from: 0, to: power.count, by: 3) where power[frame] >= least {
            let start = frame * VoiceScan.frame
            guard start + window + longest <= sound.count else { break }
            var now = Array(sound[start..<start + window])
            now = vDSP.add(-vDSP.mean(now), now)
            let own = vDSP.sumOfSquares(now)
            steps += 1
            // 70 to 400 Hz.
            for lag in stride(from: 40, to: longest, by: 2) {
                let later = sound[start + lag..<start + lag + window]
                if vDSP.dot(now, later) / (own * vDSP.sumOfSquares(later) + 1e-12).squareRoot() > 0.6 {
                    voiced += 1
                    break
                }
            }
        }
        return steps == 0 ? 0 : Float(voiced) / Float(steps)
    }

    /// How much weaker the tones from 2 to 6 kHz are than those up to 1 kHz, in decibels, below 0.
    /// Walls and distance take the high ones away. A whisper is made of them.
    static func brightness(_ sound: [Float]) -> Float {
        let size = 512
        guard let fourier = try? vDSP.DiscreteFourierTransform(
            count: size, direction: .forward, transformType: .complexComplex, ofType: Float.self) else { return 0 }
        let shape = vDSP.window(ofType: Float.self, usingSequence: .hanningDenormalized, count: size, isHalfWindow: false)
        let none = [Float](repeating: 0, count: size)
        let all = stride(from: 0, through: sound.count - size, by: size).map { start in
            let (real, other) = fourier.transform(real: vDSP.multiply(sound[start..<start + size], shape), imaginary: none)
            let power = vDSP.add(vDSP.square(real[...(size / 2)]), vDSP.square(other[...(size / 2)]))
            return (all: vDSP.sum(power), low: vDSP.sum(power[3..<32]), high: vDSP.sum(power[64..<200]))
        }
        let least = VoiceScan.loudHalf(all.map(\.all)) / 10
        let loud = all.filter { $0.all >= least }.map { VoiceScan.decibels($0.high / ($0.low + 1e-12)) }.sorted()
        return loud.isEmpty ? 0 : loud[loud.count / 2]
    }

    static func frames(_ sound: ArraySlice<Float>) -> [Float] {
        (0..<sound.count / VoiceScan.frame).map {
            vDSP.meanSquare(sound[$0 * VoiceScan.frame..<($0 + 1) * VoiceScan.frame])
        }
    }
}
