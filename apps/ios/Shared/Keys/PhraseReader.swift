import Foundation

/// Reads taps across the edge of a word. A thumb that misses space hits a letter, and one that
/// misses a letter of the lowest row hits space. And what comes next tells what a word was.
nonisolated final class PhraseReader {
    /// The word before the last space, and how it came about.
    struct Earlier {
        /// As it stands in the field.
        var written: String
        var taps: [Tap]
        /// The tap that became the space, when it could have been a letter.
        var gap: Tap?
        var previous: WordList.Previous
        /// False for a name or a word the user put back.
        var mayChange: Bool
    }

    /// How much better two words must be than one, and the other way round.
    private static let overAsWritten: Float = 2
    /// Space hit twice, the first time as a letter.
    private static let extraSpace: Float = 3
    /// Beyond this no tap was meant as space.
    private static let farFromSpace: Float = 8
    /// Beyond this, some 15 points into the space bar, a space was meant as one.
    private static let farFromLetters: Float = 3
    /// A word that fits its taps this well is not taken apart.
    private static let isPlain: Float = 3
    private static let mostParts = 4
    /// How much better the word before must fit, now that it is known what follows.
    private static let overEarlier: Float = 1.5
    /// What nobody knows is this unlikely, and more so the less it looks like English.
    private static let unknownWord: Float = -8
    private static let unknownLetters: Float = 0.5

    private let words: WordList
    private let letters: LetterModel
    /// Not the one that follows the word being written: that keeps its place in it.
    private let reader: TapReader

    init(words: WordList, letters: LetterModel) {
        self.words = words
        self.letters = letters
        reader = TapReader(words: words)
    }

    /// How well a word that is in no list stands on its own, to be held against a reading’s score.
    func unknown(_ word: [Int]) -> Float { Self.unknownWord + Self.unknownLetters * letters.log(of: word) }

    /// `taps` as several words, or nil when they are better as they would be written now.
    /// `written` has the readings of the taps as one word.
    func split(_ taps: [Tap], written: String, readings: [TapReader.Reading], after previous: WordList.Previous, own: OwnWords) -> String? {
        guard taps.dropFirst().contains(where: { $0.space < Self.farFromSpace }),
              readings.first.map({ $0.cost >= Self.isPlain }) ?? true else { return nil }
        return parts(of: taps, after: previous, own: own, over: score(of: written, taps: taps, in: readings) + Self.overAsWritten,
                     most: Self.mostParts)?.text
    }

    /// The word before and `taps` as one word, or nil when they are better as two.
    func joined(_ earlier: Earlier, _ taps: [Tap], written: String, readings: [TapReader.Reading], own: OwnWords) -> String? {
        guard let gap = earlier.gap, gap.cost.min()! < Self.farFromLetters, earlier.mayChange else { return nil }
        let before = reader.readings(of: earlier.taps, after: earlier.previous, own: own, goingOn: false, limit: 8)
        let apart = score(of: earlier.written, taps: earlier.taps, in: before) + score(of: written, taps: taps, in: readings)
        let whole = reader.readings(of: earlier.taps + [gap] + taps, after: earlier.previous, own: own, goingOn: false, limit: 1).first
        return whole.flatMap { $0.score > apart + Self.overAsWritten ? $0.text : nil }
    }

    /// The word before, when another one its taps could mean fits much better before `next`.
    func revised(_ earlier: Earlier, before next: String, own: OwnWords) -> String? {
        guard earlier.mayChange, let next = words.word(next), let typed = Letters.of(earlier.written) else { return nil }
        let found = reader.readings(of: earlier.taps, after: earlier.previous, own: own, goingOn: false, limit: 8)
        func score(_ reading: TapReader.Reading) -> Float {
            reading.word.map { reading.score + TapReader.languageWeight * words.logLikelihood(of: next, after: .word($0)) } ?? -.infinity
        }
        guard let now = found.first(where: { $0.text.lowercased() == earlier.written.lowercased() }), now.word != nil else { return nil }
        let limit = Tap.cost(of: typed, earlier.taps) + TapCorrection.slipOverKnownWord
        guard let best = found.filter({ $0.cost <= limit }).max(by: { score($0) < score($1) }), best.text != now.text,
              score(best) > score(now) + Self.overEarlier else { return nil }
        return best.text
    }

    private func score(of text: String, taps: [Tap], in readings: [TapReader.Reading]) -> Float {
        let letters = Letters.of(text) ?? []
        return readings.first { $0.text.lowercased() == text.lowercased() }?.score ?? unknown(letters) - Tap.cost(of: letters, taps)
    }

    /// The first word and the space behind it, then the same for the rest.
    private func parts(of taps: [Tap], after previous: WordList.Previous, own: OwnWords, over bar: Float, most: Int) -> (text: String, score: Float)? {
        var bar = bar, best: (text: String, score: Float)?
        if most < Self.mostParts, let one = reader.readings(of: taps, after: previous, own: own, goingOn: false, limit: 1).first, one.score > bar {
            (best, bar) = ((one.text, one.score), one.score)
        }
        guard most > 1 else { return best }
        for index in taps.indices.dropFirst() where taps[index].space < Self.farFromSpace {
            guard let first = reader.readings(of: Array(taps[..<index]), after: previous, own: own, goingOn: false, limit: 1).first
            else { continue }
            var found = (text: first.text, score: first.score - taps[index].space)
            if index == taps.indices.last {
                found.score -= Self.extraSpace
            } else {
                guard found.score > bar, let rest = parts(
                    of: Array(taps[(index + 1)...]), after: first.word.map { .word($0) } ?? .unknown, own: own,
                    over: bar - found.score, most: most - 1) else { continue }
                found = (found.text + " " + rest.text, found.score + rest.score)
            }
            if found.score > bar { (best, bar) = (found, found.score) }
        }
        return best
    }
}
