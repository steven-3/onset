import Foundation

/// Words the list does not have, or has with other capitals: the user’s vocabulary and names.
nonisolated struct OwnWords {
    struct Word: Equatable {
        var text: String
        /// Its keys, and the same with double letters merged, as a finger draws them.
        var letters: [Int]
        var merged: [Int]
        var logShare: Float
    }

    private(set) var all: [Word] = []
    private var places: [[Int]: Int] = [:]

    /// `share` is a power of ten: a vocabulary term is about as common as "bottle".
    mutating func add(_ text: String, share: Float) {
        let text = Letters.straightened(text)
        guard let letters = Letters.of(text), letters.count > 1 else { return }
        let merged = letters.enumerated().filter { $0.offset == 0 || letters[$0.offset - 1] != $0.element }.map(\.element)
        let word = Word(text: text, letters: letters, merged: merged, logShare: share * 2.302585)
        if let place = places[letters] {
            if all[place].logShare < word.logShare { all[place] = word }
        } else {
            places[letters] = all.count
            all.append(word)
        }
    }

    func word(typedAs letters: [Int]) -> Word? { places[letters].map { all[$0] } }
}
