import Foundation

/// The two files the keyboard ships with: its words and its swipe model.
struct TypingData {
    let words: WordList
    let swipes: SwipeModel

    init(folder: URL) throws {
        words = try WordList(contentsOf: folder.appending(path: "words.bin"))
        swipes = try SwipeModel(contentsOf: folder.appending(path: "swipes.bin"))
    }

    /// They are in the keyboard’s bundle only. The app finds them inside the keyboard it carries.
    static let bundled: TypingData? = {
        let keyboard = Bundle.main.builtInPlugInsURL?.appending(path: "OnsetKeyboard.appex")
        return [Bundle.main.bundleURL, keyboard].compactMap(\.self).lazy.compactMap { try? TypingData(folder: $0) }.first
    }()
}
