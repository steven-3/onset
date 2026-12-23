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
    /// Space that no tap stands for: iOS ends the keyboard just below the bar, and gives it nothing
    /// of a thumb that lands lower.
    private static let lostSpace: Float = 3
    /// Beyond this no tap was meant as space.
    private static let farFromSpace: Float = 8
    /// Beyond this, some 15 points into the space bar, a space was meant as one.
    private static let farFromLetters: Float = 3
    /// A word that fits its taps this well is not taken apart.
    private static let isPlain: Float = 3
    private static let mostParts = 4
    /// A tenth of what one word gets. More found nothing better, and each lift would wait for it.
    private static let width = 25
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
        reader = TapReader(words: words, width: Self.width)
    }

    /// How well a word that is in no list stands on its own, to be held against a reading’s score.
    func unknown(_ word: [Int]) -> Float { Self.unknownWord + Self.unknownLetters * letters.log(of: word) }

    /// `taps` as several words, or nil when they are better as they would be written now.
    /// `written` has the readings of the taps as one word.
    func split(_ taps: [Tap], written: String, readings: [TapReader.Reading], after previous: WordList.Previous, own: OwnWords) -> String? {
        guard taps.count > 1, readings.first.map({ $0.cost >= Self.isPlain }) ?? true else { return nil }
        return parts(of: taps, after: previous, own: own, over: score(of: written, taps: taps, in: readings) + Self.overAsWritten)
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

    /// The best way to read `taps` as two words or more, if it scores over `bar`. Goes once from left
    /// to right and keeps the best words up to each tap, so every stretch is read only once.
    private func parts(of taps: [Tap], after previous: WordList.Previous, own: OwnWords, over bar: Float) -> String? {
        struct Row { var words: [String] = [], score: Float = 0, last: WordList.Previous }
        var rows = [Row?](repeating: nil, count: taps.count + 1), bar = bar, best: String?
        rows[0] = Row(last: previous)
        func reach(_ index: Int, _ row: Row) {
            guard row.score > bar, row.score > rows[index]?.score ?? -.infinity else { return }
            rows[index] = row
        }
        for start in taps.indices {
            guard let row = rows[start], row.score > bar, row.words.count < Self.mostParts else { continue }
            for end in (start + 1)...taps.count where start > 0 || end < taps.count {
                guard let found = reader.readings(of: Array(taps[start..<end]), after: row.last, own: own, goingOn: false, limit: 1).first
                else { continue }
                let next = Row(words: row.words + [found.text], score: row.score + found.score, last: found.word.map { .word($0) } ?? .unknown)
                func behind(_ cost: Float) -> Row { Row(words: next.words, score: next.score - cost, last: next.last) }
                if end == taps.count {
                    if next.score > bar { (best, bar) = (next.words.joined(separator: " "), next.score) }
                    continue
                }
                // Nothing was the space, or the tap was.
                reach(end, behind(Self.lostSpace))
                guard taps[end].space < Self.farFromSpace else { continue }
                let spaced = behind(taps[end].space + (end + 1 == taps.count ? Self.extraSpace : 0))
                if end + 1 < taps.count { reach(end + 1, spaced) } else if spaced.score > bar {
                    (best, bar) = (spaced.words.joined(separator: " "), spaced.score)
                }
            }
        }
        return best
    }
}
