import Foundation

/// Lifts what is said quietly to about the loudness of the rest, before the recognizer hears it.
///
/// Apple's recognizer hears a dictation that is quiet all along, even 40 dB below a normal voice.
/// What it drops is a part that is much quieter than the part before it, such as the end of a
/// sentence: from 20 to 25 dB on whole phrases are missing. So what counts is the distance, not the
/// loudness, and it is made smaller here.
nonisolated struct Leveler {
    /// What quiet speech is lifted to, in decibels below full scale. Louder sound stays as it is.
    private static let normal: Float = -23
    /// The most a quiet part is lifted more than the loudest one, in decibels. With 15, words that
    /// are 30 dB quieter are still lost, and more than 20 saves no more of them.
    static let mostLift: Float = 20
    /// How far above the noise of the room a voice is.
    private static let overNoise: Float = 6
    /// How the measures move with every frame of 10 ms, in decibels: down to a quieter voice within
    /// a syllable or two, the loudest one forgotten slowly, the noise up slowly.
    private static let toQuieter: Float = 1, forgetting: Float = 0.01, noiseUp: Float = 0.04
    private static let frame = 160

    /// For how many frames nobody has talked.
    private var quietFrames = Int.max
    private var noise: Float?
    private var voice: Float?
    private var loudest: Float = -90
    private var gain: Float = 1
    /// Somebody other than the user talks, this loud. What they say stays as quiet as it is.
    private var other: Float?

    /// Whether somebody talked just now. The gaps inside a word are shorter than a tenth of a second.
    var hearsVoice: Bool { quietFrames < 10 }

    /// Lifts nothing until a pause, or until somebody louder talks.
    mutating func holdBack() { other = voice }

    mutating func level(_ samples: Samples) -> Samples {
        guard !samples.isEmpty else { return samples }
        var result = samples
        let frames = max(1, samples.count / Self.frame)
        for index in 0..<frames {
            let part = index * samples.count / frames..<(index + 1) * samples.count / frames
            listen(to: samples[part])
            let next = lift
            for place in part {
                // A step in loudness would click. A loud word may not wait long, so 2 ms.
                let way = min(1, Float(place - part.lowerBound + 1) / 32)
                result[place] = max(-1, min(1, samples[place] * (gain + (next - gain) * way)))
            }
            gain = next
        }
        return result
    }

    private var lift: Float {
        guard let voice, other == nil else { return 1 }
        let most = max(0, Self.normal - loudest) + Self.mostLift
        return pow(10, min(max(0, Self.normal - voice), most) / 20)
    }

    private mutating func listen(to frame: ArraySlice<Float>) {
        let power = frame.reduce(0) { $0 + $1 * $1 } / Float(frame.count)
        let loudness = max(-90, 10 * log10(power + 1e-12))
        // Whoever talks from the first moment on is not the noise.
        var noise = noise ?? min(loudness, -50)
        noise = loudness < noise ? noise + (loudness - noise) * 0.3 : min(noise + Self.noiseUp, -35)
        self.noise = noise
        // Nothing changes in a pause, so that its noise does not grow.
        guard loudness > noise + Self.overNoise else {
            if quietFrames < .max { quietFrames += 1 }
            if quietFrames >= 30 { other = nil }
            return
        }
        quietFrames = 0
        if let heard = other, loudness > heard + 5 { other = nil }
        voice = max(loudness, (voice ?? loudness) - Self.toQuieter)
        loudest = max(loudness, loudest - Self.forgetting)
    }
}
