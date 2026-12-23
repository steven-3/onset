import CoreGraphics

/// The other characters behind a key, shown in a row above it while it is held.
struct KeyOptions: Equatable {
    var items: [String]
    var chosen: Int
    /// The row, in the view of the keys.
    var frame: CGRect
    let cellWidth: CGFloat

    static let height: CGFloat = 48

    /// Nil when the key has nothing else to offer.
    init?(for key: KeyLayout.Key, uppercase: Bool, in width: CGFloat, letterWidth: CGFloat) {
        guard case .character(let text) = key.kind, let others = Self.others[text] else { return nil }
        // The row grows towards the middle of the keyboard; the key’s own character stays above it.
        let growsRight = key.frame.midX < width / 2
        let own = [text] + others
        let items = (growsRight ? own : own.reversed()).map { uppercase ? $0.uppercased() : $0 }
        // ß has no capital a key would write.
        self.items = items.filter { $0.count == 1 }
        cellWidth = min(letterWidth + 4, (width - 16) / CGFloat(self.items.count))
        chosen = growsRight ? 0 : self.items.count - 1

        let wide = cellWidth * CGFloat(self.items.count)
        let x = growsRight ? key.frame.midX - cellWidth / 2 : key.frame.midX + cellWidth / 2 - wide
        frame = CGRect(x: min(max(8, x), width - 8 - wide), y: max(2, key.frame.minY - Self.height - 6),
                       width: wide, height: Self.height)
    }

    /// The finger chooses by moving sideways, wherever it is.
    mutating func choose(at x: CGFloat) {
        chosen = min(items.count - 1, max(0, Int((x - frame.minX) / cellWidth)))
    }

    private static let others: [String: [String]] = [
        "a": ["à", "á", "â", "ä", "æ", "ã", "å", "ā"],
        "c": ["ç", "ć", "č"],
        "d": ["ð", "ď"],
        "e": ["é", "è", "ê", "ë", "ē", "ę", "ė"],
        "g": ["ğ"],
        "i": ["í", "ì", "î", "ï", "ī", "į"],
        "l": ["ł"],
        "n": ["ñ", "ń", "ň"],
        "o": ["ó", "ò", "ô", "ö", "õ", "ø", "œ", "ō"],
        "r": ["ř"],
        "s": ["ß", "ś", "š", "ş"],
        "t": ["þ", "ť"],
        "u": ["ú", "ù", "û", "ü", "ū", "ů"],
        "y": ["ý", "ÿ"],
        "z": ["ž", "ź", "ż"],
        ".": ["…"],
        "?": ["¿"],
        "!": ["¡"],
        "’": ["‘", "'", "`"],
        "”": ["“", "„", "»", "«", "\""],
        "-": ["–", "—", "•"],
        "/": ["\\"],
        "$": ["€", "£", "¥", "₩", "₹", "¢"],
        "&": ["§"],
        "0": ["°"],
        "%": ["‰"],
        "=": ["≠", "≈"],
    ]
}
