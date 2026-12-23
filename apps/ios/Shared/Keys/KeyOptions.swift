import CoreGraphics

/// The other characters behind a key, shown above it while it is held.
struct KeyOptions: Equatable {
    /// The lower row first. Only “a” has a second one.
    let items: [String]
    let columns: Int
    var chosen: Int
    /// The rows, in the view of the keys.
    let frame: CGRect
    let cellWidth: CGFloat

    /// Around the cells, at the sides and, where there is room, above and below.
    static let inset: CGFloat = 10
    static let rowHeight: CGFloat = 67.67
    static let cellHeight: CGFloat = 47.67
    /// From the middle of a cell down to the baseline.
    static let baseline: CGFloat = 7.36

    /// Nil when the key has nothing else to offer.
    init?(for key: KeyLayout.Key, uppercase: Bool, in layout: KeyLayout) {
        guard case .character(let text) = key.kind,
              let rows = Self.whole[text] ?? Self.marks[text].map({
                  // The row grows towards the middle of the keyboard.
                  [key.frame.midX < layout.place.size.width / 2 ? text + $0 : String($0.reversed()) + text]
              }) else { return nil }
        let shown = rows.map { row in
            // ß has no capital a key would write, and ı has the one of i.
            row.map { (own: String($0) == text, text: uppercase ? $0.uppercased() : String($0)) }
                .filter { $0.own || $0.text.count == 1 && $0.text != text.uppercased() }
        }
        items = shown.flatMap { $0.map(\.text) }
        columns = shown[0].count
        chosen = shown[0].firstIndex(where: \.own) ?? 0

        let left = layout.keys[0].frame.minX, right = layout.place.size.width
        cellWidth = min(layout.letterWidth + 4, (right - 2 * Self.inset) / CGFloat(columns))
        let wide = cellWidth * CGFloat(columns) + 2 * Self.inset
        // The key’s own character stays above it where the screen lets it.
        let wanted = key.frame.midX - Self.inset - cellWidth * (CGFloat(chosen) + 0.5)
        let x = min(max(min(left, right - wide), wanted), right - wide)
        // iOS cuts off what stands above our view, so the rows move closer there.
        let high = min(Self.rowHeight * CGFloat(shown.count), key.frame.minY - KeyLayout.popoverGap)
        frame = CGRect(x: x, y: key.frame.minY - KeyLayout.popoverGap - high, width: wide, height: high)
    }

    func cell(_ index: Int) -> CGRect {
        let rows = CGFloat((items.count + columns - 1) / columns), high = frame.height / rows
        let height = min(Self.cellHeight, high - 4)
        return CGRect(x: frame.minX + Self.inset + CGFloat(index % columns) * cellWidth,
                      y: frame.maxY - CGFloat(index / columns) * high - (high + height) / 2, width: cellWidth, height: height)
    }

    /// The finger chooses by moving sideways, wherever it is, and between two rows by going up.
    mutating func choose(at point: CGPoint) {
        let column = min(columns - 1, max(0, Int((point.x - frame.minX - Self.inset) / cellWidth)))
        let isUpper = items.count > columns && point.y < frame.midY
        chosen = min(items.count - 1, column + (isUpper ? columns : 0))
    }

    /// In the order of Apple’s keyboard, with the key’s own character where it stands there.
    private static let whole: [String: [String]] = [
        "a": ["aàáâäǎ", "æãåāăą"], "c": ["cçćčċ"], "d": ["dďð"], "e": ["ëéeèêěẽēėę"], "g": ["gğġ"],
        "i": ["įıīĩïíìiîǐ"], "k": ["ķk"], "l": ["ľļłl"], "n": ["ňņńñn"], "o": ["őōõøœǒöóòoô"], "r": ["rř"],
        "s": ["sßşșśš"], "t": ["tțťþ"], "u": ["ųůűũüúùuûǔū"], "y": ["ÿŷýy"], "z": ["zźžż"],
        "$": ["₽¥€$¢£₩"],
    ]
    private static let marks: [String: String] = [
        ".": "…", "?": "¿", "!": "¡", "’": "‘'`", "”": "“„»«\"", "-": "–—•", "/": "\\", "&": "§",
        "0": "°", "%": "‰", "=": "≠≈",
    ]
}
