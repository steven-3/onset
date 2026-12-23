import Foundation

/// Decides whether a word is left alone.
///
/// The numbers are set on simulated typing over sentences that are in no test, against words
/// typed on purpose: rare words of the list, names, and words of other languages.
nonisolated enum TapCorrection {
    /// How much better another word must be before a real word is replaced.
    static let overKnownWord: Float = 2
    /// A real word is only replaced by one the touches nearly hit: a finger in the middle of its
    /// keys meant what it typed. The key beside it is 4.6 away.
    static let slipOverKnownWord: Float = 3.6
    /// A word only the phone’s dictionary has, "linch" or "teff", is rarer than all of ours.
    static let phoneWord: Float = -13
    static let slipOverPhoneWord: Float = 8
    /// What the phone suggests for a word nobody knows, and our list does not have.
    static let phoneGuess: Float = -9
    /// The same for a word with the same letters but other capitals or an apostrophe.
    static let overSameKeys: Float = 3.5
    /// "its" and "were" are common themselves, so "it’s" and "we’re" must be much likelier.
    static let commonShare: Float = -10.5
    static let overCommonWord: Float = 6
    static let reach: Float = 14
    static let reachBase: Float = 3
    static let reachPerLetter: Float = 2

    /// A name the user wrote with a capital changes only for a plain slip, and only to a name.
    static let reachForNames: Float = 4

    /// How far a word nobody knows may be from the one that replaces it.
    static func limit(letters: Int, isName: Bool) -> Float {
        min(isName ? reachForNames : reach, reachBase + reachPerLetter * Float(letters))
    }

    /// What was typed, before anything is corrected.
    struct Typed {
        var text: String
        /// How badly the touches hit their own letters.
        var cost: Float
        /// How well it stands if nobody knows it: see `PhraseReader.unknown`.
        var unknown: Float
        var isKnown: Bool
        var isName = false
    }

    static func choose(_ typed: Typed, readings: [TapReader.Reading], words: WordList?, after previous: WordList.Previous) -> String? {
        let plain = Letters.straightened(typed.text), own = words?.word(typed.text)
        let limit = !typed.isKnown ? limit(letters: plain.count, isName: typed.isName)
            : typed.cost + (own == nil ? slipOverPhoneWord : slipOverKnownWord)
        guard let best = readings.first(where: { $0.cost <= limit }), best.text != plain else { return nil }

        guard typed.isKnown else {
            guard best.score > typed.unknown - typed.cost else { return nil }
            return typed.isName && best.text.first?.isLowercase == true ? nil : best.text
        }
        guard let words, let own else { return best.score > phoneWord - typed.cost + overKnownWord ? best.text : nil }
        if best.word == own { return best.text }
        let score = TapReader.languageWeight * words.logLikelihood(of: own, after: previous) - typed.cost
        // "cant" is a word too, but the same keys nearly always mean "can’t".
        let isSameKeys = Letters.of(best.text) == Letters.of(typed.text)
        // Several comets, not something of a comet’s.
        if isSameKeys, let word = best.word, words.logShare(word) < commonShare { return nil }
        let margin = !isSameKeys ? overKnownWord : words.logShare(own) < commonShare ? overSameKeys : overCommonWord
        return best.score - score > margin ? best.text : nil
    }
}
