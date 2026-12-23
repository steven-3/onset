import CoreGraphics

/// Which key a touch is for.
enum KeyKind: Hashable, Sendable {
    case character(String)
    case space, returnKey, delete, shift
    /// 123, #+= and ABC in the full keyboard.
    case layer(KeyLayer)
    case resize(KeyboardSize)
    case emoji
    case globe

    var letter: Int? {
        guard case .character(let text) = self, text.utf8.count == 1, let byte = text.utf8.first,
              (97...122).contains(byte) else { return nil }
        return Int(byte) - 97
    }
}

/// Fields for which Apple’s keyboard has other keys beside space.
enum FieldKind: Sendable { case text, email, address, webSearch }

/// How high the rows are and how far each one listens, from the bottom of our view up. The keys
/// and the bar above them both go by it. The numbers are Apple’s, measured in the iOS 27.2 simulator.
struct KeyRows: Equatable, Sendable {
    let count: Int
    let height: CGFloat
    let gap: CGFloat
    /// iOS ends our view 4 above the bottom of Apple’s last row, and gives us no touch below it. So
    /// upright every row stands 4 higher than Apple’s: that much less of the space bar is lost.
    let below: CGFloat
    /// Thumbs land low, so a row listens from this far above it to this far above the next one.
    let reach: CGFloat
    /// The first row listens up to the bar: a thumb that missed q to p by a lot still typed.
    let firstReach: CGFloat

    init(_ layer: KeyLayer, isLandscape: Bool, isPad: Bool = false) {
        count = layer != .compact ? 4 : isLandscape ? 1 : 2
        height = isLandscape ? 32 : Tokens.Size.keyHeight
        gap = isLandscape ? 8 : Tokens.Size.rowGap
        below = isLandscape ? 2 : isPad ? 4 : 0
        reach = isPad ? gap / 2 : isLandscape ? 2 : 4.5
        firstReach = isPad ? gap / 2 : isLandscape ? (layer == .compact ? 3 : 8) : layer == .compact ? 8 : 19
    }

    /// From one row to the next.
    var pitch: CGFloat { height + gap }
    /// From the top of the first row to the bottom of the view.
    var fullHeight: CGFloat { CGFloat(count - 1) * pitch + height + below }
    /// The same from where a finger is on a key and no longer on the bar.
    var touchHeight: CGFloat { fullHeight + firstReach }
}

/// Where every key stands, for any width. Pure geometry, from section 3 of DESIGN.md.
///
/// Positions are in the keyboard’s own view. Rows are measured from its bottom, so the keys stay
/// where they are when the bar above them grows.
struct KeyLayout: Equatable, Sendable {
    struct Key: Equatable, Sendable {
        var kind: KeyKind
        /// What is drawn, on whole pixels.
        var frame: CGRect
        /// What answers to a finger. These cover the view below the bar without gaps or overlaps.
        var touchArea: CGRect
    }

    struct Place: Equatable, Sendable {
        var size: CGSize
        /// The safe area at each side, for a phone lying down.
        var sideInset: CGFloat = 0
        var isLandscape = false
        var isPad = false
        var showsGlobe = false
        var field = FieldKind.text
        /// Pixels in a point.
        var scale: CGFloat = 3
    }

    let layer: KeyLayer
    let place: Place
    let keys: [Key]
    let letterWidth: CGFloat
    /// From the middle of one letter to the next, and of one row to the next.
    let pitch: CGSize
    /// Everything above this belongs to the bar.
    let top: CGFloat
    /// The middle of the top left letter.
    private let letterOrigin: CGPoint
    /// How far below its middle a row is listening.
    let lowerTouch: CGFloat

    init(_ layer: KeyLayer, in place: Place) {
        let metrics = Metrics(place)
        let high = KeyRows(layer, isLandscape: place.isLandscape, isPad: place.isPad)
        self.layer = layer
        self.place = place
        letterWidth = metrics.letter
        pitch = CGSize(width: metrics.pitch, height: high.pitch)
        let firstRow = place.size.height - high.fullHeight
        top = firstRow - high.firstReach
        letterOrigin = CGPoint(x: metrics.margin + metrics.letter / 2, y: firstRow + high.height / 2)
        lowerTouch = high.gap / 2 - high.reach

        func snap(_ value: CGFloat) -> CGFloat { (value * place.scale).rounded() / place.scale }
        let rows = Self.rows(layer, metrics: metrics, showsGlobe: place.showsGlobe, field: place.field)
        var keys: [Key] = []
        for (index, row) in rows.enumerated() {
            let isLast = index == rows.count - 1
            let y = firstRow + CGFloat(index) * high.pitch
            let areaTop = index == 0 ? top : y - high.reach
            let areaBottom = isLast ? place.size.height : y + high.pitch - high.reach
            for (column, item) in row.enumerated() {
                let left = column == 0 ? 0 : (row[column - 1].end + item.x) / 2
                let right = column == row.count - 1 ? place.size.width : (item.end + row[column + 1].x) / 2
                let x = snap(item.x)
                keys.append(Key(
                    kind: item.kind,
                    frame: CGRect(x: x, y: y, width: snap(item.end) - x, height: high.height),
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
        CGPoint(x: (point.x - letterOrigin.x) / pitch.width, y: (point.y - letterOrigin.y) / pitch.height)
    }

    /// The same for a tap, in the middle of a letter where the finger is in the middle of its area.
    func tapPoint(_ point: CGPoint) -> CGPoint {
        gridPoint(CGPoint(x: point.x, y: point.y - lowerTouch))
    }

    /// Between a key and what stands above it.
    static let popoverGap: CGFloat = 3

    /// The place of the popover of a key, above it and inside our view: iOS cuts off what stands
    /// outside a keyboard.
    func popover(over key: Key) -> CGRect {
        let isWide = key.frame.width > letterWidth + 1, bottom = key.frame.minY - Self.popoverGap
        let width = (isWide ? key.frame.width : letterWidth) + 24
        let height = min(place.isLandscape ? 64.33 : 65.67, bottom)
        return CGRect(x: min(max(0, key.frame.midX - width / 2), place.size.width - width), y: bottom - height,
                      width: width, height: height)
    }

    func viewPoint(_ point: CGPoint) -> CGPoint {
        CGPoint(x: letterOrigin.x + point.x * pitch.width, y: letterOrigin.y + point.y * pitch.height)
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
        var margin, right, gap, letter: CGFloat
        /// 123 and the key beside it, shift and delete, return.
        var small, side, returnKey: CGFloat
        var isLandscape: Bool

        init(_ place: Place) {
            isLandscape = place.isLandscape
            if isLandscape {
                margin = place.sideInset + Tokens.Size.keyMarginLandscape
            } else {
                // An iPad gets the keys of a phone, centred.
                margin = max(0, (place.size.width - Tokens.Size.keyboardWidth) / 2) + (place.isPad ? 6.8 : Tokens.Size.keyMargin)
            }
            right = place.size.width - margin
            gap = place.isPad ? 6.7 : Tokens.Size.keyGap
            letter = (right - margin - 9 * gap) / 10
            if place.isPad {
                small = letter * 1.366
                side = small
                returnKey = letter * 2.8
            } else {
                // Apple gives each key a share of the row, and takes the gap off it.
                let row = right - margin + gap
                small = row * (isLandscape ? 0.1 : 0.125) - gap
                side = row * 0.13 - gap
                returnKey = row * (isLandscape ? 0.2 : 0.25) - gap
            }
        }

        var pitch: CGFloat { letter + gap }
        func column(_ index: CGFloat) -> CGFloat { margin + index * pitch }
    }

    static func rows(_ layer: KeyLayer, metrics m: Metrics, showsGlobe: Bool, field: FieldKind) -> [[Item]] {
        switch layer {
        case .compact where m.isLandscape:
            return [compactRow(m, showsGlobe: showsGlobe)]
        case .compact:
            return [punctuation(m, leading: .layer(.numbers)),
                    bottom(m, showsGlobe: showsGlobe, leading: [(.resize(.full), m.returnKey)])]
        case .letters:
            return [letters("qwertyuiop", from: 0, m), letters("asdfghjkl", from: 0.5, m),
                    [Item(kind: .shift, x: m.margin, width: m.side)] + letters("zxcvbnm", from: 1.5, m)
                        + [Item(kind: .delete, x: m.right - m.side, width: m.side)],
                    bottom(m, showsGlobe: showsGlobe, leading: [(.layer(.numbers), m.small), (.emoji, m.small)], field: field)]
        case .numbers:
            return [letters("1234567890", from: 0, m), letters("-/:;()$&@”", from: 0, m),
                    punctuation(m, leading: .layer(.symbols)),
                    bottom(m, showsGlobe: showsGlobe, leading: [(.layer(.letters), m.small), (.emoji, m.small)])]
        case .symbols:
            return [letters("[]{}#%^*+=", from: 0, m), letters("_\\|~<>€£¥•", from: 0, m),
                    punctuation(m, leading: .layer(.numbers)),
                    bottom(m, showsGlobe: showsGlobe, leading: [(.layer(.letters), m.small), (.emoji, m.small)])]
        }
    }

    static func letters(_ text: String, from start: CGFloat, _ m: Metrics) -> [Item] {
        text.enumerated().map { Item(kind: .character(String($1)), x: m.column(start + CGFloat($0)), width: m.letter) }
    }

    /// Five wide keys where z to m stand, between a function key and delete.
    static func punctuation(_ m: Metrics, leading: KeyKind) -> [Item] {
        let width = (7 * m.pitch - 5 * m.gap) / 5
        return [Item(kind: leading, x: m.margin, width: m.side)]
            + ".,?!’".enumerated().map {
                Item(kind: .character(String($1)), x: m.column(1.5) + CGFloat($0) * (width + m.gap), width: width)
            }
            + [Item(kind: .delete, x: m.right - m.side, width: m.side)]
    }

    /// `field` puts its marks between space and return, at Apple’s widths. An address has no space.
    static func bottom(_ m: Metrics, showsGlobe: Bool, leading: [(KeyKind, CGFloat)], field: FieldKind = .text) -> [Item] {
        var x = m.margin
        var items = (leading + (showsGlobe ? [(.globe, m.small)] : [])).map { kind, width in
            defer { x += width + m.gap }
            return Item(kind: kind, x: x, width: width)
        }
        let row = m.right - m.margin + m.gap
        let returnKey = field == .webSearch && !m.isLandscape ? row * 0.175 - m.gap : m.returnKey
        let returnStart = m.right - returnKey
        if field == .address {
            let width = (returnStart - x) / 3 - m.gap
            for mark in [".", "/", ".com"] {
                items.append(Item(kind: .character(mark), x: x, width: width))
                x += width + m.gap
            }
            return items + [Item(kind: .returnKey, x: returnStart, width: returnKey)]
        }
        let marks = field == .email ? ["@", "."] : field == .webSearch ? ["."] : []
        let width = field == .email ? m.small : m.letter
        let marksStart = returnStart - CGFloat(marks.count) * (width + m.gap)
        items.append(Item(kind: .space, x: x, width: marksStart - m.gap - x))
        for (index, mark) in marks.enumerated() {
            items.append(Item(kind: .character(mark), x: marksStart + CGFloat(index) * (width + m.gap), width: width))
        }
        return items + [Item(kind: .returnKey, x: returnStart, width: returnKey)]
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
