import Foundation

/// How loud somebody speaks, 0...1 for every 50 ms of sound: the heights of the waveform.
///
/// The scale follows the voice. An iPhone held in the hand hears most voices so quietly that on a
/// fixed one the bars hardly leave the ground. Here the loudest syllables of the last seconds reach
/// the top, the quiet ones between them stay low, and the room alone draws nothing.
nonisolated struct LoudnessMeter {
    /// The samples one level stands for, as long as one bar.
    static let piece = 800

    /// From the loudest syllables down to a bar that is still flat, in decibels.
    private static let span: Float = 30
    /// The top stays a little above the voice, so that most bars are not cut to one height.
    private static let headroom: Float = 2
    /// How far above the noise of the room a voice begins.
    private static let overNoise: Float = 5
    /// Above 1: short bars get shorter and the tall ones stand out.
    private static let contrast: Float = 1.4
    /// How the measures move with every piece, in decibels: a loud word is forgotten within a few
    /// seconds, and the noise comes up slowly.
    private static let forgetting: Float = 0.15, noiseUp: Float = 0.2

    private var power: Float = 0
    private var count = 0
    private var noise: Float?
    /// A quiet voice, until there is one to go by.
    private var loudest: Float = -38

    /// The levels of the pieces that these samples complete.
    mutating func levels(of samples: Samples) -> [Float] {
        var levels: [Float] = []
        for sample in samples {
            power += sample * sample
            count += 1
            if count == Self.piece {
                levels.append(level(of: 10 * log10(power / Float(count) + 1e-12)))
                (power, count) = (0, 0)
            }
        }
        return levels
    }

    private mutating func level(of decibels: Float) -> Float {
        let loudness = max(-90, decibels)
        // Whoever talks from the first moment on is not the noise.
        let before = noise ?? min(loudness, -50)
        let noise = loudness < before ? before + (loudness - before) * 0.7 : min(before + Self.noiseUp, -35)
        self.noise = noise
        loudest = max(loudness, loudest - Self.forgetting)
        let top = loudest + Self.headroom
        let bottom = max(noise + Self.overNoise, top - Self.span)
        let height = (loudness - bottom) / max(10, top - bottom)
        return pow(min(1, max(0, height)), Self.contrast)
    }
}
