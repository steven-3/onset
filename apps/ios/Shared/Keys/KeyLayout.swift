import CoreGraphics

/// Which key a touch is for.
enum KeyKind: Hashable, Sendable {
    case character(String)
    case space, returnKey, delete, shift
    /// 123, #+= and ABC in the full keyboard.
    case layer(KeyLayer)
    case resize(KeyboardSize)
    case globe

    var letter: Int? {
        guard case .character(let text) = self, text.utf8.count == 1, let byte = text.utf8.first,
              (97...122).contains(byte) else { return nil }
        return Int(byte) - 97
    }
}

/// Where every key stands, for any width. Pure geometry, from section 3 of DESIGN.md.
///
/// Positions are in the keyboard’s own view. Rows are measured from its bottom, so the keys stay
/// where they are when the bar above them grows.
struct KeyLayout: Equatable, Sendable {
    struct Key: Equatable, Sendable {
        var kind: KeyKind
        /// What is drawn.
        var frame: CGRect
        /// What answers to a finger. These cover the view below the bar without gaps or overlaps.
        var touchArea: CGRect
    }

    struct Place: Equatable, Sendable {
        var size: CGSize
        /// The safe area at each side, for a phone lying down.
        var sideInset: CGFloat = 0
        var isLandscape = false
        var showsGlobe = false
    }

    let layer: KeyLayer
    let keys: [Key]
    let letterWidth: CGFloat
    /// From the middle of one letter to the next, and of one row to the next.
    let pitch: CGSize
    /// Everything above this belongs to the bar.
    let top: CGFloat

    /// The height of the whole view with a resting bar.
    static func height(for layer: KeyLayer, isLandscape: Bool) -> CGFloat {
        switch (layer, isLandscape) {
        case (.compact, false): Tokens.Size.compactHeight
        case (_, false): Tokens.Size.fullHeight
        case (.compact, true): 82
        case (_, true): 181
        }
    }

    init(_ layer: KeyLayer, in place: Place) {
        let metrics = Metrics(place, layer: layer)
        self.layer = layer
        letterWidth = metrics.letter
        pitch = CGSize(width: metrics.letter + metrics.gap, height: metrics.rowHeight + metrics.rowGap)

        let rows = Self.rows(layer, metrics: metrics, showsGlobe: place.showsGlobe)
        let bottom = place.size.height - metrics.below
        let firstRow = bottom - CGFloat(rows.count) * pitch.height + metrics.rowGap
        // The bar ends 7 above the keys in Compact and 5 in Full: halfway is its touch area too.
        let barGap: CGFloat = place.isLandscape ? (layer == .compact ? 6 : 4) : (layer == .compact ? 7 : 5)
        top = firstRow - barGap / 2

        var keys: [Key] = []
        for (index, row) in rows.enumerated() {
            let y = firstRow + CGFloat(index) * pitch.height
            let areaTop = index == 0 ? top : y - metrics.rowGap / 2
            let areaBottom = index == rows.count - 1 ? place.size.height : y + metrics.rowHeight + metrics.rowGap / 2
            for (column, item) in row.enumerated() {
                let left = column == 0 ? 0 : (row[column - 1].end + item.x) / 2
                let right = column == row.count - 1 ? place.size.width : (item.end + row[column + 1].x) / 2
                keys.append(Key(
                    kind: item.kind,
                    frame: CGRect(x: item.x, y: y, width: item.width, height: metrics.rowHeight),
                    touchArea: CGRect(x: left, y: areaTop, width: right - left, height: areaBottom - areaTop)))
            }
        }
        self.keys = keys
    }

    /// The key under a finger, or nil over the bar. A finger beyond an edge has the nearest key.
    func index(at point: CGPoint) -> Int? {
        guard point.y >= top else { return nil }
        let last = keys[keys.count - 1].touchArea
        let x = min(max(point.x, 0), last.maxX - 0.01), y = min(point.y, last.maxY - 0.01)
        return keys.firstIndex { $0.touchArea.contains(CGPoint(x: x, y: y)) }
    }

    func index(of kind: KeyKind) -> Int? { keys.firstIndex { $0.kind == kind } }

    /// A point of the view in keys: see `KeyGrid`. Only for the letters.
    func gridPoint(_ point: CGPoint) -> CGPoint {
        let origin = letterOrigin
        return CGPoint(x: (point.x - origin.x) / pitch.width, y: (point.y - origin.y) / pitch.height)
    }

    func viewPoint(_ point: CGPoint) -> CGPoint {
        CGPoint(x: letterOrigin.x + point.x * pitch.width, y: letterOrigin.y + point.y * pitch.height)
    }

    /// The middle of the top left letter.
    private var letterOrigin: CGPoint {
        CGPoint(x: keys[0].frame.minX + letterWidth / 2, y: keys[0].frame.midY)
    }
}

private extension KeyLayout {
    struct Item {
        var kind: KeyKind
        var x: CGFloat
        var width: CGFloat
        var end: CGFloat { x + width }
    }

    struct Metrics {
        var margin, gap, rowGap, rowHeight, below, letter, function, returnKey: CGFloat
        var right: CGFloat
        var isLandscape: Bool

        init(_ place: Place, layer: KeyLayer) {
            isLandscape = place.isLandscape
            // An iPad gets the same keys, centred.
            let spare = max(0, (place.size.width - 2 * place.sideInset - (isLandscape ? 860 : 620)) / 2)
            margin = place.sideInset + spare + (isLandscape ? 6 : Tokens.Size.keyMargin)
            right = place.size.width - margin
            gap = isLandscape ? 6 : Tokens.Size.keyGap
            rowGap = isLandscape ? 8 : Tokens.Size.rowGap
            rowHeight = isLandscape ? (layer == .compact ? 32 : 27.3) : Tokens.Size.keyHeight
            below = isLandscape && layer != .compact ? 3 : 4
            letter = (right - margin - 9 * gap) / 10
            function = letter * (isLandscape ? 1.3 : 44.8 / 32.8)
            returnKey = letter * (isLandscape ? 2 : 92 / 32.8)
        }

        var pitch: CGFloat { letter + gap }
        func column(_ index: CGFloat) -> CGFloat { margin + index * pitch }
    }

    static func rows(_ layer: KeyLayer, metrics m: Metrics, showsGlobe: Bool) -> [[Item]] {
        switch layer {
        case .compact where m.isLandscape:
            return [compactRow(m, showsGlobe: showsGlobe)]
        case .compact:
            return [punctuation(m, leading: .layer(.numbers)),
                    bottom(m, showsGlobe: showsGlobe, leading: [(.resize(.full), m.returnKey)])]
        case .letters:
            return [letters("qwertyuiop", from: 0, m), letters("asdfghjkl", from: 0.5, m),
                    [Item(kind: .shift, x: m.margin, width: m.function)] + letters("zxcvbnm", from: 1.5, m)
                        + [Item(kind: .delete, x: m.right - m.function, width: m.function)],
                    bottom(m, showsGlobe: showsGlobe, leading: [(.layer(.numbers), m.function), (.resize(.compact), m.function)])]
        case .numbers:
            return [letters("1234567890", from: 0, m), letters("-/:;()$&@”", from: 0, m),
                    punctuation(m, leading: .layer(.symbols)),
                    bottom(m, showsGlobe: showsGlobe, leading: [(.layer(.letters), m.function), (.resize(.compact), m.function)])]
        case .symbols:
            return [letters("[]{}#%^*+=", from: 0, m), letters("_\\|~<>€£¥•", from: 0, m),
                    punctuation(m, leading: .layer(.numbers)),
                    bottom(m, showsGlobe: showsGlobe, leading: [(.layer(.letters), m.function), (.resize(.compact), m.function)])]
        }
    }

    static func letters(_ text: String, from start: CGFloat, _ m: Metrics) -> [Item] {
        text.enumerated().map { Item(kind: .character(String($1)), x: m.column(start + CGFloat($0)), width: m.letter) }
    }

    /// Five wide keys where z to m stand, between a function key and delete.
    static func punctuation(_ m: Metrics, leading: KeyKind) -> [Item] {
        let width = (7 * m.pitch - 5 * m.gap) / 5
        return [Item(kind: leading, x: m.margin, width: m.function)]
            + ".,?!’".enumerated().map {
                Item(kind: .character(String($1)), x: m.column(1.5) + CGFloat($0) * (width + m.gap), width: width)
            }
            + [Item(kind: .delete, x: m.right - m.function, width: m.function)]
    }

    static func bottom(_ m: Metrics, showsGlobe: Bool, leading: [(KeyKind, CGFloat)]) -> [Item] {
        var x = m.margin
        var items = (leading + (showsGlobe ? [(.globe, m.function)] : [])).map { kind, width in
            defer { x += width + m.gap }
            return Item(kind: kind, x: x, width: width)
        }
        let returnStart = m.right - m.returnKey
        items.append(Item(kind: .space, x: x, width: returnStart - m.gap - x))
        items.append(Item(kind: .returnKey, x: returnStart, width: m.returnKey))
        return items
    }

    static func compactRow(_ m: Metrics, showsGlobe: Bool) -> [Item] {
        // Drawn 738 wide: 56 for the small keys, 72 for delete and return.
        let small = (m.right - m.margin) * 56 / 738, large = small * 72 / 56
        var x = m.margin
        let kinds: [KeyKind] = [.resize(.full), .layer(.numbers)] + (showsGlobe ? [.globe] : [])
            + ".,?!’".map { .character(String($0)) }
        var items = kinds.map { kind in
            defer { x += small + m.gap }
            return Item(kind: kind, x: x, width: small)
        }
        let returnStart = m.right - large, deleteStart = returnStart - m.gap - large
        items.append(Item(kind: .space, x: x, width: deleteStart - m.gap - x))
        items.append(Item(kind: .delete, x: deleteStart, width: large))
        items.append(Item(kind: .returnKey, x: returnStart, width: large))
        return items
    }
}
