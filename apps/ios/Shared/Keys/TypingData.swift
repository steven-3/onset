import Foundation

/// The files the keyboard ships with: its words, how English a row of letters looks, and its swipe model.
nonisolated struct TypingData {
    let words: WordList
    let letters: LetterModel
    /// Read again when a swipe needs it after `letGoOfSwipes`.
    var swipes: SwipeModel? { swipeFile.model }
    private let swipeFile: SwipeFile

    init(folder: URL) throws {
        words = try WordList(contentsOf: folder.appending(path: "words.bin"))
        letters = try LetterModel(contentsOf: folder.appending(path: "letters.bin"))
        swipeFile = try SwipeFile(folder.appending(path: "swipes.bin"))
    }

    /// iOS is short of memory. The model is 2 MB, more than all else here: the words are mapped from
    /// their file and take none.
    func letGoOfSwipes() { swipeFile.letGo() }

    private final class SwipeFile {
        private let url: URL
        private var loaded: SwipeModel?
        init(_ url: URL) throws {
            self.url = url
            loaded = try SwipeModel(contentsOf: url)
        }
        var model: SwipeModel? {
            if loaded == nil { loaded = try? SwipeModel(contentsOf: url) }
            return loaded
        }
        func letGo() { loaded = nil }
    }

    /// They are in the keyboard’s bundle only. The app finds them inside the keyboard it carries.
    @MainActor static let bundled: TypingData? = {
        let keyboard = Bundle.main.builtInPlugInsURL?.appending(path: "OnsetKeyboard.appex")
        return [Bundle.main.bundleURL, keyboard].compactMap(\.self).lazy.compactMap { try? TypingData(folder: $0) }.first
    }()
}
