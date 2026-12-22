import Foundation
#if canImport(UIKit)
import UIKit
#endif

/// What the phone itself knows about words, beside our own list.
protocol Spelling: AnyObject {
    func knows(_ word: String) -> Bool
    /// Its own ideas for a word nobody knows, best first.
    func guesses(for word: String) -> [String]
    /// Names from Contacts, and the text replacements from Settings by what is typed.
    var names: [String] { get }
    var replacements: [String: String] { get }
}

#if canImport(UIKit)
/// `UITextChecker` for the dictionary, `UILexicon` for names and replacements.
final class SystemSpelling: Spelling {
    private let checker = UITextChecker()
    private let language: String
    private var known: [String: Bool] = [:]
    private(set) var names: [String] = []
    private(set) var replacements: [String: String] = [:]

    init(language: String = "en_US") { self.language = language }

    /// From `UIInputViewController.requestSupplementaryLexicon`.
    func learn(_ lexicon: UILexicon) {
        names = []
        replacements = [:]
        for entry in lexicon.entries {
            if entry.userInput.lowercased() == entry.documentText.lowercased() {
                names.append(entry.documentText)
            } else {
                replacements[entry.userInput.lowercased()] = entry.documentText
            }
        }
    }

    func knows(_ word: String) -> Bool {
        if let answer = known[word] { return answer }
        // The words of one message, not a diary.
        if known.count > 500 { known.removeAll() }
        let range = NSRange(location: 0, length: word.utf16.count)
        let wrong = checker.rangeOfMisspelledWord(in: word, range: range, startingAt: 0, wrap: false, language: language)
        known[word] = wrong.location == NSNotFound
        return known[word]!
    }

    func guesses(for word: String) -> [String] {
        let range = NSRange(location: 0, length: word.utf16.count)
        return checker.guesses(forWordRange: range, in: word, language: language) ?? []
    }
}
#endif
