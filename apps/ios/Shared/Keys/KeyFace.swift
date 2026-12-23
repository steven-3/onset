import CoreGraphics

/// What is drawn on a key, and where. Sizes and places are Apple’s, measured in the iOS 27.2
/// simulator: section 3 of DESIGN.md.
struct KeyFace: Hashable {
    enum Content: Hashable {
        case text(String)
        /// An SF Symbol.
        case symbol(String)
        /// “#+=”, which no font has like this: bars.
        case marks
        /// The laughing face of the emoji key, which SF Symbols has for Apple alone.
        case grin
        case nothing
    }

    /// What the key is made of.
    enum Plate: Hashable {
        case key
        /// Turns pale below its popover, where the other keys turn dark.
        case letter
        /// Search, send, go, done.
        case main
        /// The same under a finger: like a plain key at rest.
        case mainHeld
        /// The same while the field has no text yet.
        case off
    }

    var content: Content
    var plate = Plate.key
    var size: CGFloat
    /// Of a text, below the top of the key.
    var baseline: CGFloat = 0
    /// Lower case is a little lighter than the rest.
    var isLight = false
    /// How much wider than the font draws it.
    var stretch: CGFloat = 1
    /// From the middle of the key: to the right, and for a symbol also down.
    var nudge: CGFloat = 0
    var drop: CGFloat = 0
    /// Nothing would happen: the symbol is faint.
    var isOff = false

    init(_ key: KeyLayout.Key, layer: KeyLayer = .letters, isShifted: Bool = false, isCapsLocked: Bool = false,
         returnKey: ReturnKey = ReturnKey(), isLandscape: Bool = false) {
        content = .nothing
        size = isLandscape ? 18 : 19
        switch key.kind {
        case .character(let text):
            let isLetter = key.kind.letter != nil
            self = Self(text: isLetter && (isShifted || isCapsLocked) ? text.uppercased() : text, isLandscape: isLandscape)
            plate = .letter
            // Apple centres the letters on keys at whole points, and only then moves the keys to pixels.
            nudge = key.frame.minX.rounded() - key.frame.minX
            // The full stop beside space, in fields for addresses, is a letter among letters.
            if text == ".", key.frame.width < 45, !isLandscape { (size, baseline) = (23, 26.4) }
        case .space:
            break
        case .returnKey:
            content = .symbol(returnKey.symbol)
            drop = returnKey.symbol == "return" ? (isLandscape ? -0.55 : -0.5) : isLandscape ? -1.35 : -1.65
            if returnKey.symbol == "chevron.right" { (isLight, stretch, nudge) = (true, 0.77, -1) }
            isOff = !returnKey.isEnabled
            if returnKey.isMain { plate = isOff ? .off : .main }
        case .delete:
            content = .symbol("delete.left")
            (nudge, drop, stretch) = isLandscape ? (0.2, 0, 1.02) : (0.2, 0.9, 1.012)
        case .shift:
            content = .symbol(isCapsLocked ? "capslock.fill" : isShifted ? "shift.fill" : "shift")
            (nudge, drop) = isLandscape ? (0, -0.33) : (-0.33, 0.55)
        case .layer(.symbols):
            content = .marks
        case .layer(.numbers):
            // Smaller in the place of shift, and lying down.
            let isForShift = layer != .letters
            content = .text("123")
            size = isForShift || isLandscape ? 16 : 19
            if isForShift, !isLandscape { nudge = -0.6 }
            baseline = !isLandscape ? 27 : isForShift ? 21 : 21.67
        case .layer, .resize(.full):
            content = .text("ABC")
            size = 19
            baseline = isLandscape ? 21.67 : 27
        case .emoji:
            content = .grin
            drop = -0.65
        case .resize(.compact):
            break
        case .globe:
            content = .symbol("globe")
        }
    }

    /// One character on a key.
    init(text: String, isLandscape: Bool) {
        content = .text(text)
        // Apple draws lower case larger than capitals, so that both look alike in size.
        isLight = text.count == 1 && text.first?.isLowercase == true
        size = isLandscape ? (isLight ? 22 : 20) : (isLight ? 25 : 23)
        let line: CGFloat = isLandscape ? (isLight ? 21.67 : 22.67) : 28
        let scale: CGFloat = isLandscape ? 20.0 / 23 : 1
        baseline = line
        switch text {
        case "(", ")", "[", "]", "{", "}": baseline = line - 1.27 * scale
        case "-", "@", "•": baseline = line - 1.6 * scale
        case "+", "=": baseline = line - 1.85 * scale
        case "<", ">": baseline = line - 2.1 * scale
        case ":", "#": (size, baseline) = (size + 4, line + 1)
        case ".", ",", "_": (size, baseline) = (size + 4, line + 3)
        case "*": (size, baseline) = (size * 1.4, line + 9 * scale)
        case ".com": (size, baseline) = (19, line - 1)
        case "/", "\\", "|": (size, baseline, stretch) = (size * 0.88, line - 2.05 * scale, 1.18)
        default: break
        }
    }

    /// The letter in the popover above a key, `scale` smaller where there is less room.
    func inPopover(baseline: CGFloat, isLandscape: Bool, scale: CGFloat) -> Self {
        var large = self
        // “.com” is as wide as three letters.
        let isWord = if case .text(let text) = content { text.count > 1 } else { false }
        large.size = (isWord ? 26 : isLandscape ? 37 : 38) * scale
        large.baseline = baseline
        (large.stretch, large.nudge) = (1, 0)
        return large
    }

    /// One of the choices of a held key.
    init(choice text: String, baseline: CGFloat) {
        (content, size) = (.text(text), 22)
        self.baseline = baseline
    }

    /// While a finger is on the key.
    var pressed: Self {
        var face = self
        if plate == .main { face.plate = .mainHeld }
        if content == .symbol("delete.left") { face.content = .symbol("delete.left.fill") }
        return face
    }
}

/// What the return key does in the field underneath.
struct ReturnKey: Hashable {
    var symbol = "return"
    /// What VoiceOver says.
    var name = "Return"
    /// It ends the matter: search, send, go. Blue, as on Apple’s keyboard.
    var isMain = false
    /// Some fields want text first.
    var isEnabled = true
}

extension KeyKind {
    /// What VoiceOver says. Letters and digits speak for themselves.
    func spokenName(isCapital: Bool, returnKey: ReturnKey) -> String {
        switch self {
        case .character(let text): isCapital && letter != nil ? text.uppercased() : Self.marks[text] ?? text
        case .space: "Space"
        case .returnKey: returnKey.name
        case .delete: "Delete"
        case .shift: "Shift"
        case .layer(.numbers): "Numbers"
        case .layer(.symbols): "Symbols"
        case .layer: "Letters"
        case .resize(.compact): "Compact keyboard"
        case .resize(.full): "Letters, full keyboard"
        case .emoji: "Emoji"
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
