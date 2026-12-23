import Foundation

/// One letter the user tapped, and how badly each other letter would explain the same touch.
nonisolated struct Tap: Equatable, Sendable {
    /// The letter that was typed, 0 for a.
    var letter: Int
    /// For each letter, how much less likely it is than the best one: 0 is as likely, 8.5 is
    /// "the finger was nowhere near it".
    var cost: [Float]
    /// The same for space.
    var space = Tap.far

    static let far: Float = 8.5
    /// A spelling mistake and no slip: seperate, calender.
    private static let wrongVowel: Float = 5
    private static let vowels = [0, 4, 8, 14, 20]
    /// How widely fingers scatter around the middle of a key, in keys and in rows.
    static let scatterX: Float = 0.33
    static let scatterY: Float = 0.30

    /// From what the key surface saw. A letter it does not name was far away.
    init?(_ text: String, candidates: [String: Double]) {
        guard let letters = Letters.of(text), letters.count == 1 else { return nil }
        letter = letters[0]
        guard let best = candidates.values.max(), best > 0 else {
            self = Self(letter: letters[0])
            return
        }
        cost = Array(repeating: Self.far, count: 26)
        for (text, chance) in candidates where chance > 0 {
            guard let near = Letters.of(text)?.first else { continue }
            cost[near] = min(Self.far, Float(-log(chance / best)))
        }
        cost[letter] = min(cost[letter], 0.5)
        if Self.vowels.contains(letter) {
            for vowel in Self.vowels { cost[vowel] = min(cost[vowel], Self.wrongVowel) }
        }
        if let chance = candidates[" "], chance > 0 { space = min(Self.far, Float(-log(chance / best))) }
    }

    /// A tap that became a space, as the letter it could have been. Nil far from every letter.
    init?(space letters: [String: Double]) {
        guard let (text, _) = letters.max(by: { $0.value < $1.value }), let letter = Letters.of(text)?.first else { return nil }
        self.letter = letter
        cost = Array(repeating: Self.far, count: 26)
        for (text, chance) in letters where chance > 0 {
            guard let near = Letters.of(text)?.first else { continue }
            cost[near] = min(Self.far, Float(-log(chance)))
        }
        space = 0
    }

    /// A letter whose touch nobody saw: typed before the keyboard opened, or by VoiceOver.
    init(letter: Int) {
        self.letter = letter
        cost = Self.costs(x: KeyGrid.x[letter], y: KeyGrid.y[letter])
    }

    /// How badly `taps` hit the letters of a word of the same length.
    static func cost(of letters: [Int], _ taps: [Tap]) -> Float {
        zip(taps, letters).reduce(0) { $0 + $1.0.cost[$1.1] }
    }

    /// For a finger at a place in keys.
    static func costs(x: Float, y: Float) -> [Float] {
        let squares = (0..<26).map { letter in
            let dx = (x - KeyGrid.x[letter]) / scatterX, dy = (y - KeyGrid.y[letter]) / scatterY
            return (dx * dx + dy * dy) / 2
        }
        let best = squares.min() ?? 0
        return squares.map { min(far, $0 - best) }
    }
}
