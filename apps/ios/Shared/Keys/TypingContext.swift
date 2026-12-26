import Foundation

/// What a text field asks of the keyboard, from its `UITextInputTraits`.
struct FieldRules: Equatable {
    enum Capitals { case none, words, sentences, all }
    var capitals = Capitals.sentences
    /// Words are looked at: suggested in the bar and corrected.
    var corrects = true
    /// Off: a correction is only suggested, and what was typed stays.
    var correctsByItself = true
    /// Curly quotes. Off for code, addresses and passwords.
    var curlsQuotes = true
    /// Two hyphens become a dash, three full stops an ellipsis.
    var joinsDashes = true
    var joinsDots = true
    /// A space of ours around swiped words. Addresses and passwords have none.
    var addsSpaces = true
}

/// Reads the text around the cursor: which word is being written and what it follows.
struct TypingContext {
    let before: String
    /// The letters and apostrophes right before the cursor.
    let word: String
    /// The word is part of an address, a hashtag or a number, or the cursor stands inside it.
    let isSpecial: Bool
    let isSentenceStart: Bool
    /// The word before this one, when nothing but a space is between them.
    let previousWord: String?

    init(before: String, after: String = "") {
        self.before = before
        let chunk = String(before.reversed().prefix { !$0.isWhitespace }.reversed())
        let word = String(chunk.reversed().prefix { $0.isLetter || Self.isApostrophe($0) }.reversed())
            .trimmingPrefix(while: Self.isApostrophe)
        self.word = String(word)
        let lead = chunk.dropLast(word.count)
        isSpecial = after.first.map { $0.isLetter || $0.isNumber } ?? false
            || lead.contains { "@#/_\\~".contains($0) || $0.isNumber }
            || lead.contains(".") && !lead.hasSuffix("..")

        let rest = before.dropLast(word.count)
        isSentenceStart = Self.startsSentence(after: rest)
        if rest.last == " ", let last = rest.dropLast().last, last.isLetter {
            previousWord = String(rest.dropLast().reversed().prefix { $0.isLetter || Self.isApostrophe($0) }.reversed())
        } else {
            previousWord = nil
        }
    }

    static func isApostrophe(_ character: Character) -> Bool { character == "’" || character == "'" }

    static func startsSentence(after text: some StringProtocol) -> Bool {
        guard let last = text.last else { return true }
        if last.isNewline { return true }
        guard last.isWhitespace else {
            // An opening quote or bracket at the very start.
            return "“‘\"'([".contains(last) && startsSentence(after: text.dropLast())
        }
        let line = text.reversed().drop { $0.isWhitespace && !$0.isNewline }
        guard let end = line.first else { return true }
        if end.isNewline { return true }
        let closed = line.drop { "”’\"')]".contains($0) }
        guard let mark = closed.first, ".!?".contains(mark) else { return false }
        let lastWord = closed.prefix { !$0.isWhitespace }.reversed().drop { "“‘\"'([".contains($0) }
        return !["e.g.", "i.e.", "vs.", "a.m.", "p.m.", "approx."].contains(String(lastWord).lowercased())
    }

    /// Whether the next letter should be a capital in this field.
    func wantsCapital(_ rule: FieldRules.Capitals) -> Bool {
        switch rule {
        case .none: false
        case .all: true
        case .words: before.last.map { $0.isWhitespace } ?? true
        case .sentences: word.isEmpty && isSentenceStart
        }
    }
}

private extension String {
    func trimmingPrefix(while matches: (Character) -> Bool) -> Substring { drop(while: matches) }
}

/// Capitals of what was typed, carried over to the word that replaces it.
enum Capitals {
    static func apply(of typed: String, to word: String) -> String {
        let letters = typed.filter(\.isLetter)
        if letters.count > 1, letters.allSatisfy(\.isUppercase) { return word.uppercased() }
        guard letters.first?.isUppercase == true else { return word }
        return first(of: word)
    }

    static func first(of word: String) -> String {
        guard let first = word.first, first.isLowercase else { return word }
        // iPhone, macOS and eBay stay as they are.
        if word.dropFirst().contains(where: \.isUppercase) { return word }
        return first.uppercased() + word.dropFirst()
    }
}
