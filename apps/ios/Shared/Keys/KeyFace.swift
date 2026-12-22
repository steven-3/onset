import CoreGraphics

/// What is drawn on a key, and what VoiceOver calls it.
struct KeyFace: Hashable {
    enum Content: Hashable {
        case text(String)
        /// An SF Symbol.
        case symbol(String)
    }

    var content: Content
    var size: CGFloat
    /// "space" is quieter than the rest.
    var isQuiet = false

    init(_ key: KeyLayout.Key, isShifted: Bool = false, isCapsLocked: Bool = false,
         returnLabel: String? = nil, isLandscape: Bool = false) {
        let letterSize: CGFloat = isLandscape ? 20 : 24, wordSize: CGFloat = isLandscape ? 15 : 17
        switch key.kind {
        case .character(let text):
            let isLetter = key.kind.letter != nil
            content = .text(isLetter && (isShifted || isCapsLocked) ? text.uppercased() : text)
            size = isLetter || text.first?.isNumber == true ? letterSize : letterSize - 1
        case .space:
            content = .text("space")
            size = wordSize - (isLandscape ? 0 : 1)
            isQuiet = true
        case .returnKey:
            content = returnLabel.map { .text($0) } ?? .symbol("return")
            size = wordSize
        case .delete:
            content = .symbol("delete.left")
            size = wordSize + 1
        case .shift:
            content = .symbol(isCapsLocked ? "capslock.fill" : isShifted ? "shift.fill" : "shift")
            size = wordSize + 1
        case .layer(let layer):
            content = .text(Self.name(of: layer))
            size = wordSize
        case .resize(.full):
            content = .text(Self.name(of: .letters))
            size = wordSize
        case .resize(.compact):
            content = .symbol("rectangle.compress.vertical")
            size = wordSize + 1
        case .globe:
            content = .symbol("globe")
            size = wordSize + 1
        }
    }

    /// A character in a popover.
    init(text: String, size: CGFloat) {
        content = .text(text)
        self.size = size
    }

    private static func name(of layer: KeyLayer) -> String {
        switch layer {
        case .letters, .compact: "ABC"
        case .numbers: "123"
        case .symbols: "#+="
        }
    }
}

extension KeyKind {
    /// What VoiceOver says. Letters and digits speak for themselves.
    func spokenName(isCapital: Bool, returnLabel: String?) -> String {
        switch self {
        case .character(let text): isCapital && letter != nil ? text.uppercased() : Self.marks[text] ?? text
        case .space: "Space"
        case .returnKey: returnLabel?.capitalized ?? "Return"
        case .delete: "Delete"
        case .shift: "Shift"
        case .layer(.numbers): "Numbers"
        case .layer(.symbols): "Symbols"
        case .layer: "Letters"
        case .resize(.compact): "Compact keyboard"
        case .resize(.full): "Letters, full keyboard"
        case .globe: "Next keyboard"
        }
    }

    private static let marks = [
        ".": "Period", ",": "Comma", "?": "Question mark", "!": "Exclamation mark", "’": "Apostrophe",
        "-": "Hyphen", "/": "Slash", ":": "Colon", ";": "Semicolon", "(": "Left parenthesis", ")": "Right parenthesis",
        "$": "Dollar sign", "&": "Ampersand", "@": "At sign", "”": "Quotation mark", "[": "Left bracket",
        "]": "Right bracket", "{": "Left brace", "}": "Right brace", "#": "Number sign", "%": "Percent", "^": "Caret",
        "*": "Asterisk", "+": "Plus", "=": "Equals", "_": "Underscore", "\\": "Backslash", "|": "Vertical bar",
        "~": "Tilde", "<": "Less than", ">": "Greater than", "€": "Euro sign", "£": "Pound sign", "¥": "Yen sign",
        "•": "Bullet",
    ]
}
