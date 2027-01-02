import Foundation

/// Where in a dictation the loudest voice speaks, and where somebody far softer does. It goes by
/// loudness alone, in frames of 10 ms, and by the sound as the microphone heard it, before
/// `Leveler`. Whose voice it is, `VoiceListener` asks a model.
nonisolated struct VoiceScan: Sendable {
    static let frame = 160

    /// This much above the quietest moments, in decibels, somebody talks.
    private static let overNoise: Float = 6
    /// Sound this close to the loudness of the loudest voice is taken for that voice.
    private static let nearby: Float = 5
    /// How much softer somebody is who does not hold the iPhone. At twice the distance a voice is
    /// 6 dB softer.
    static let far: Float = 8
    /// About a syllable. Loudness is that of so many frames together.
    private static let syllable = 15
    /// Kept beside the loudest voice, for the soft beginnings and ends of its words.
    private static let beside = 20
    /// A pause this long ends a stretch, and so does a voice this much louder or softer.
    private static let pause = 30
    private static let otherLoudness: Float = 10
    /// A shorter stretch says too little about who it is.
    private static let least = 100
    /// A longer one is cut, so that a sentence of the user in it counts.
    private static let most = 400

    /// How loud the loudest voice is, as a power.
    private(set) var loudest: Float = 0
    /// Somebody talks.
    private(set) var talks: [Bool] = []
    /// The loudest voice talks.
    private(set) var near: [Bool] = []
    /// Where only somebody softer talks, long enough to tell who it is.
    private(set) var stretches: [Range<Int>] = []

    /// Nothing when too little was said.
    init?(power: [Float]) {
        let count = power.count
        guard count >= 60 else { return nil }
        let smooth = Self.smoothed(power)
        let noise = max(smooth.sorted()[count / 20], Self.power(-75))
        talks = smooth.map { $0 > noise * Self.power(Self.overNoise) }
        let spoken = zip(smooth, talks).filter(\.1).map(\.0).sorted()
        guard spoken.count >= 60 else { return nil }
        let top = spoken[spoken.count * 95 / 100] * Self.power(-15)
        loudest = Self.loudHalf(ofSorted: spoken.drop { $0 <= top })
        let least = loudest * Self.power(-Self.nearby)
        near = zip(smooth, talks).map { $0 > least && $1 }
        stretches = Self.stretches(power, talks, Self.widened(near, by: Self.beside))
    }

    /// The frames of the loudest voice, with the soft ones in between.
    var nearFrames: [Int] {
        let wide = Self.widened(near, by: 8)
        return near.indices.filter { wide[$0] && talks[$0] }
    }

    private static func stretches(_ power: [Float], _ talks: [Bool], _ near: [Bool]) -> [Range<Int>] {
        // Pieces without any pause first. The newest frame of the loudest voice parts two of them.
        var pieces: [Range<Int>] = []
        var lastNear = -1
        for index in talks.indices {
            if near[index] { lastNear = index } else if talks[index] {
                if let last = pieces.last, index - last.upperBound < 5, lastNear < last.lowerBound {
                    pieces[pieces.count - 1] = last.lowerBound..<index + 1
                } else {
                    pieces.append(index..<index + 1)
                }
            }
        }
        var joined: [Range<Int>] = []
        for piece in pieces {
            if let last = joined.last, piece.lowerBound - last.upperBound < pause,
               !near[last.upperBound..<piece.lowerBound].contains(true),
               abs(decibels(loudHalf(power[piece]) / max(loudHalf(power[last]), 1e-12))) < otherLoudness {
                joined[joined.count - 1] = last.lowerBound..<piece.upperBound
            } else {
                joined.append(piece)
            }
        }
        // Cut from the front, so that the parts stay the same while somebody talks on.
        return joined.filter { $0.count >= least }.flatMap { whole in
            let parts = max(1, (whole.count - least) / most + 1)
            return (0..<parts).map { part in
                let start = whole.lowerBound + part * most
                return start..<(part == parts - 1 ? whole.upperBound : start + most)
            }
        }
    }

    // MARK: Loudness

    static func power(_ decibels: Float) -> Float { pow(10, decibels / 10) }
    static func decibels(_ power: Float) -> Float { 10 * log10(max(power, 1e-12)) }

    /// How loud somebody is while they talk: the louder half of it.
    static func loudHalf(_ power: some Collection<Float>) -> Float { loudHalf(ofSorted: power.sorted()[...]) }
    private static func loudHalf(ofSorted power: ArraySlice<Float>) -> Float {
        guard !power.isEmpty else { return 0 }
        let loud = power.suffix(power.count - power.count / 2)
        return loud.reduce(0, +) / Float(loud.count)
    }

    private static func smoothed(_ power: [Float]) -> [Float] {
        let half = syllable / 2
        var sum: Float = power.prefix(half).reduce(0, +)
        return power.indices.map { index in
            if index + half < power.count { sum += power[index + half] }
            if index - half - 1 >= 0 { sum -= power[index - half - 1] }
            // The running sum drifts by a little.
            return max(0, sum) / Float(syllable)
        }
    }

    private static func widened(_ frames: [Bool], by reach: Int) -> [Bool] {
        var result = frames
        var last = -reach - 1
        for index in frames.indices {
            if frames[index] { last = index } else if index - last <= reach { result[index] = true }
        }
        last = frames.count + reach
        for index in frames.indices.reversed() {
            if frames[index] { last = index } else if last - index <= reach { result[index] = true }
        }
        return result
    }
}
