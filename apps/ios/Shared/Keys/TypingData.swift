import Foundation

/// The files the keyboard ships with: its words, how English a row of letters looks, and its swipe model.
struct TypingData {
    let words: WordList
    let letters: LetterModel
    let swipes: SwipeModel

    init(folder: URL) throws {
        words = try WordList(contentsOf: folder.appending(path: "words.bin"))
        letters = try LetterModel(contentsOf: folder.appending(path: "letters.bin"))
        swipes = try SwipeModel(contentsOf: folder.appending(path: "swipes.bin"))
    }

    /// They are in the keyboard’s bundle only. The app finds them inside the keyboard it carries.
    static let bundled: TypingData? = {
        let keyboard = Bundle.main.builtInPlugInsURL?.appending(path: "OnsetKeyboard.appex")
        return [Bundle.main.bundleURL, keyboard].compactMap(\.self).lazy.compactMap { try? TypingData(folder: $0) }.first
    }()
}
