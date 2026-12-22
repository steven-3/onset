import Foundation

/// Decides whether a word is left alone.
enum TapCorrection {
    /// How much better another word must be before a real word is replaced.
    static let overKnownWord: Float = 4.5
    /// A real word is only replaced by one the touches nearly hit: a finger in the middle of its
    /// keys meant what it typed.
    static let slipOverKnownWord: Float = 3.6
    /// The same for a word with the same letters but other capitals or an apostrophe.
    static let overSameKeys: Float = 2.5
    /// "its" and "were" are common themselves, so "it’s" and "we’re" must be much likelier.
    static let commonShare: Float = -10.5
    static let overCommonWord: Float = 6
    static let reach: Float = 9
    static let reachBase: Float = 2
    static let reachPerLetter: Float = 1.7

    /// A name the user wrote with a capital changes only for a plain slip, and only to a name.
    static let reachForNames: Float = 4

    /// How far a word nobody knows may be from the one that replaces it.
    static func limit(letters: Int, isName: Bool) -> Float {
        min(isName ? reachForNames : reach, reachBase + reachPerLetter * Float(letters))
    }

    static func choose(typed: String, readings: [TapReader.Reading], isKnown: Bool, isName: Bool = false,
                       words: WordList?, after previous: WordList.Previous) -> String? {
        let plain = Letters.straightened(typed)
        // A word nobody knows is replaced only by one it could be a slip of.
        let limit = isKnown ? slipOverKnownWord : limit(letters: plain.count, isName: isName)
        guard let best = readings.first(where: { $0.cost <= limit }) else { return nil }
        if best.text == plain { return nil }

        if isKnown {
            guard let words, let own = words.word(typed) else {
                // The phone knows it and we do not: a rare word, meant as typed.
                return nil
            }
            if best.word == own { return best.text }
            let typedScore = TapReader.languageWeight * words.logLikelihood(of: own, after: previous)
            // "cant" is a word too, but the same keys nearly always mean "can’t".
            let isSameKeys = Letters.of(best.text) == Letters.of(typed)
            let margin = !isSameKeys ? overKnownWord : words.logShare(own) < commonShare ? overSameKeys : overCommonWord
            return best.score - typedScore > margin ? best.text : nil
        }
        return isName && best.text.first?.isLowercase == true ? nil : best.text
    }
}
