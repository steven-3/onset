import CoreGraphics
import Testing
@testable import Onset

@Suite struct KeyLayoutTests {
    private static let widths: [CGFloat] = [320, 375, 390, 402, 430, 440]
    private static let lyingWidths: [CGFloat] = [568, 667, 844, 874, 956]
    private static let padWidths: [CGFloat] = [620, 744, 1024]
    private static let layers: [KeyLayer] = [.compact, .letters, .numbers, .symbols]

    private func layout(_ layer: KeyLayer, width: CGFloat = 402, landscape: Bool = false, pad: Bool = false,
                        globe: Bool = false, extra: CGFloat = 0) -> KeyLayout {
        let height = KeyRows(layer, isLandscape: landscape, isPad: pad).touchHeight + 61
        // A phone lying down: iOS gives a keyboard a safe area of 75 where an app has 62.
        return KeyLayout(layer, in: .init(size: CGSize(width: width, height: height + extra), sideInset: landscape ? 75 : 0,
                                          isLandscape: landscape, isPad: pad, showsGlobe: globe))
    }

    private func frame(_ kind: KeyKind, in layout: KeyLayout) throws -> CGRect {
        layout.keys[try #require(layout.index(of: kind))].frame
    }

    /// The left edge and the width of a key of Apple’s keyboard, measured in the iOS 27.2 simulator.
    private struct Apple {
        var kind: KeyKind, x: CGFloat, width: CGFloat
        init(_ kind: KeyKind, _ x: CGFloat, _ width: CGFloat) { (self.kind, self.x, self.width) = (kind, x, width) }
        init(_ text: String, _ x: CGFloat, _ width: CGFloat) { self.init(.character(text), x, width) }
    }

    /// Row by row: how far its top is from the bottom of our view, how high it is, and its keys.
    private func compare(_ rows: [(up: CGFloat, height: CGFloat, keys: [Apple])], in layout: KeyLayout) throws {
        let bottom = layout.keys.map(\.touchArea.maxY).max()!
        for row in rows {
            for key in row.keys {
                let ours = try frame(key.kind, in: layout)
                #expect(abs(ours.minX - key.x) < 0.01 && abs(ours.width - key.width) < 0.01, "\(key.kind) \(ours)")
                #expect(abs(bottom - ours.minY - row.up) < 0.01 && ours.height == row.height, "\(key.kind) \(ours)")
            }
        }
    }

    @Test func theLettersStandWhereApplesDo() throws {
        try compare([
            (205, 43, [.init("q", 6.67, 33.33), .init("w", 46, 33.67), .init("e", 85.67, 33.33), .init("r", 125, 33.67),
                       .init("t", 164.67, 33.33), .init("y", 204, 33.67), .init("o", 322.67, 33.33), .init("p", 362, 33.67)]),
            (151, 43, [.init("a", 26.33, 33.33), .init("s", 65.67, 33.67), .init("g", 184.33, 33.33), .init("l", 342.33, 33.33)]),
            (97, 43, [.init(.shift, 6.67, 45.33), .init("z", 65.67, 33.67), .init("m", 302.67, 33.67), .init(.delete, 350, 45.67)]),
            // iOS ends our view 4 above the bottom of Apple’s last row, so upright all rows are 4 higher.
            (43, 43, [.init(.layer(.numbers), 6.67, 43.33), .init(.emoji, 56, 43.33),
                      .init(.space, 105.33, 191.33), .init(.returnKey, 302.67, 93)]),
        ].map(rounded), in: layout(.letters))
    }

    @Test func theMarksStandWhereApplesDo() throws {
        try compare([
            (205, 43, [.init("1", 6.67, 33.33), .init("0", 362, 33.67)]),
            (151, 43, [.init("-", 6.67, 33.33), .init("(", 164.67, 33.33), .init("”", 362, 33.67)]),
            (97, 43, [.init(.layer(.symbols), 6.67, 45.33), .init(".", 65.67, 49.33), .init(",", 121, 49.33),
                      .init("?", 176.33, 49.33), .init("!", 231.67, 49.33), .init("’", 287, 49.33), .init(.delete, 350, 45.67)]),
        ].map(rounded), in: layout(.numbers))
    }

    @Test func lyingDownTheKeysStandWhereApplesDo() throws {
        try compare([
            (154, 32, [.init("q", 79, 66.33), .init("w", 151.33, 66), .init("t", 367.67, 66.33), .init("p", 728.67, 66.33)]),
            (114, 32, [.init("a", 115, 66.33), .init("g", 404, 66), .init("l", 692.67, 66.33)]),
            (74, 32, [.init(.shift, 79, 88), .init("z", 187.33, 66.33), .init("m", 620.67, 66), .init(.delete, 707, 88)]),
            (34, 32, [.init(.layer(.numbers), 79, 66.33), .init(.emoji, 151.33, 66),
                      .init(.space, 223.33, 427.33), .init(.returnKey, 656.67, 138.33)]),
        ].map(rounded), in: layout(.letters, width: 874, landscape: true))
        try compare([
            (74, 32, [.init(".", 187.33, 95), .init(",", 288.33, 95), .init("?", 389.33, 95.33), .init("!", 490.67, 95),
                      .init("’", 591.67, 95)]),
        ].map(rounded), in: layout(.numbers, width: 874, landscape: true))
    }

    /// 123 and emoji share the place that 123 has alone when no other keyboard is switched on.
    @Test func fieldsForAddressesHaveTheirMarksWhereAppleHasThem() throws {
        let height = KeyRows(.letters, isLandscape: false).touchHeight
        for (field, keys) in [
            (FieldKind.email, [Apple(.space, 105.33, 92.67), .init("@", 204, 43.33), .init(".", 253.33, 43.33), .init(.returnKey, 302.67, 93)]),
            (.address, [.init(".", 105.33, 59.67), .init("/", 171, 60), .init(".com", 237, 59.67), .init(.returnKey, 302.67, 93)]),
            (.webSearch, [.init(.space, 105.33, 181.67), .init(".", 293, 33.33), .init(.returnKey, 332.33, 63.33)]),
        ] {
            let layout = KeyLayout(.letters, in: .init(size: CGSize(width: 402, height: height), field: field))
            for key in keys {
                let ours = try frame(key.kind, in: layout)
                #expect(abs(ours.minX - key.x) < 0.7 && abs(ours.width - key.width) < 0.7, "\(field) \(key.kind) \(ours)")
            }
        }
    }

    /// The table has two digits, the screen thirds of a point.
    private func rounded(_ row: (up: CGFloat, height: CGFloat, keys: [Apple])) -> (up: CGFloat, height: CGFloat, keys: [Apple]) {
        func third(_ value: CGFloat) -> CGFloat { (value * 3).rounded() / 3 }
        return (row.up, row.height, row.keys.map { Apple($0.kind, third($0.x), third($0.width)) })
    }

    /// Apple’s line between two rows is 9 below the upper one and 2 above the lower one: thumbs land low.
    @Test func aRowReachesFurtherDownThanUp() throws {
        for landscape in [false, true] {
            let keys = layout(.letters, width: landscape ? 874 : 402, landscape: landscape)
            for (upper, lower) in [("t", "g"), ("g", "v")] {
                let above = try frame(.character(upper), in: keys), below = try frame(.character(lower), in: keys)
                let x = min(above.maxX, below.maxX) - 5
                let line = below.minY - (landscape ? 2 : 4.5)
                #expect(keys.index(at: CGPoint(x: x, y: line - 0.1)).map { keys.keys[$0].kind } == .character(upper))
                #expect(keys.index(at: CGPoint(x: x, y: line + 0.1)).map { keys.keys[$0].kind } == .character(lower))
            }
            let q = try frame(.character("q"), in: keys)
            #expect(keys.top == q.minY - (landscape ? 8 : 19), "up to the bar")
            let bottom = CGPoint(x: q.midX, y: keys.keys.map(\.touchArea.maxY).max()! - 0.1)
            #expect(keys.index(at: bottom).map { keys.keys[$0].kind } == .layer(.numbers))
        }
    }

    /// Reading a tap and the areas of the keys agree on where a row begins.
    @Test func aTapIsReadWhereItsKeyListens() throws {
        for landscape in [false, true] {
            let keys = layout(.letters, width: landscape ? 874 : 402, landscape: landscape)
            for letter in 0..<26 {
                let area = keys.keys[try #require(keys.index(of: .character(Letters.character(letter))))].touchArea
                for y in [area.minY + 0.5, area.maxY - 0.5] where area.minY > keys.top || y > area.midY {
                    let point = CGPoint(x: try frame(.character(Letters.character(letter)), in: keys).midX, y: y)
                    #expect(LetterTouch(at: keys.tapPoint(point)).letter == letter)
                }
            }
        }
    }

    @Test func anIPadKeepsItsKeys() throws {
        let keys = layout(.letters, width: 620, pad: true)
        let q = try frame(.character("q"), in: keys), space = try frame(.space, in: keys)
        let bottom = keys.keys.map(\.touchArea.maxY).max()!
        #expect(abs(q.minX - 6.8) < 0.2 && abs(q.width - 54.6) < 0.4 && q.height == 43)
        #expect(bottom - q.minY == 209 && bottom - space.maxY == 4 && space.height == 43)
    }

    /// The third row of the numbers is Compact’s first one, in the same place on the screen.
    @Test func punctuationDoesNotMoveBetweenCompactAndNumbers() throws {
        let compact = layout(.compact), numbers = layout(.numbers)
        for mark in ".,?!’" {
            let a = try frame(.character(String(mark)), in: compact), b = try frame(.character(String(mark)), in: numbers)
            #expect(a.minX == b.minX && a.width == b.width)
            #expect(try frame(.space, in: compact).minY - a.minY == frame(.space, in: numbers).minY - b.minY)
        }
    }

    /// Every point below the bar has exactly one key, at every width, upright and lying down.
    @Test(arguments: [KeyLayer.compact, .letters, .numbers, .symbols]) func touchAreasHaveNoGapsAndNoOverlaps(_ layer: KeyLayer) {
        for (landscape, pad, widths) in [(false, false, Self.widths), (true, false, Self.lyingWidths), (false, true, Self.padWidths)] {
            for width in widths {
                for globe in [false, true] {
                    let keys = layout(layer, width: width, landscape: landscape, pad: pad, globe: globe)
                    let height = keys.keys.map(\.touchArea.maxY).max()!
                    let area = keys.keys.reduce(0) { $0 + $1.touchArea.width * $1.touchArea.height }
                    #expect(abs(area - width * (height - keys.top)) < 1, "\(layer) at \(width)")
                    for y in stride(from: keys.top + 0.5, to: height, by: 7) {
                        for x in stride(from: 0.5, to: width, by: 9) {
                            let hits = keys.keys.count { $0.touchArea.contains(CGPoint(x: x, y: y)) }
                            #expect(hits == 1)
                        }
                    }
                    #expect(keys.keys.allSatisfy { $0.touchArea.contains($0.frame) })
                }
            }
        }
    }

    @Test func theStripOfTheBarHasNoKey() {
        let keys = layout(.letters)
        #expect(keys.index(at: CGPoint(x: 380, y: keys.top - 0.5)) == nil)
        #expect(keys.index(at: CGPoint(x: 380, y: keys.top + 0.5)).map { keys.keys[$0].kind } == .character("p"))
    }

    @Test func keysStayAtTheBottomWhenTheBarGrows() throws {
        let resting = try frame(.space, in: layout(.letters)), tall = try frame(.space, in: layout(.letters, extra: 34))
        #expect(tall.minY - resting.minY == 34)
    }

    @Test func theGlobeStandsLeftOfSpace() throws {
        for layer in Self.layers {
            let keys = layout(layer, globe: true)
            let globe = try #require(keys.index(of: .globe))
            #expect(layer == .compact || keys.keys[globe + 1].kind == .space)
            #expect(layout(layer).index(of: .globe) == nil)
        }
        #expect(try frame(.space, in: layout(.letters, globe: true)).width > 130)
    }

    @Test func anIPadCentresTheKeys() throws {
        let keys = layout(.letters, width: 1024, pad: true)
        let q = try frame(.character("q"), in: keys), p = try frame(.character("p"), in: keys)
        #expect(abs(q.minX + p.maxX - 1024) < 0.01 && p.maxX - q.minX < 620)
    }

    /// Apple’s popover: 24 wider than its key, 65.67 high, 3 above it, and never past the screen.
    @Test func thePopoverStandsWhereApplesDoes() throws {
        for (text, x, width) in [("t", CGFloat(152.57), CGFloat(57.53)), ("q", 0, 57.76), ("p", 344.57, 57.43)] {
            let keys = layout(.letters), key = keys.keys[try #require(keys.index(of: .character(text)))]
            let popover = keys.popover(over: key)
            #expect(abs(popover.minX - x) < 0.34 && abs(popover.width - width) < 0.34, "\(popover)")
            #expect(abs(popover.maxY - key.frame.minY + 3) < 0.01 && abs(popover.height - 65.67) < 0.01)
        }
    }

    /// iOS cuts off what stands above our view, so each popover has to fit into the real one.
    @Test func everyPopoverIsInsideTheView() {
        for layer in Self.layers {
            for landscape in [false, true] {
                let height = BarMetrics(size: layer == .compact ? .compact : .full, isLandscape: landscape).keyboardHeight(isTall: false)
                let keys = KeyLayout(layer, in: .init(size: CGSize(width: landscape ? 724 : 402, height: height), isLandscape: landscape))
                for key in keys.keys {
                    let popover = keys.popover(over: key)
                    #expect(popover.minY >= 0 && popover.minX >= 0 && popover.maxX <= keys.place.size.width && popover.height > 30)
                    #expect(landscape || layer == .compact || popover.height > 65)
                }
            }
        }
    }

    /// The decoder and the drawing agree on where the letters are, at any width.
    @Test func lettersHaveTheSamePlaceInKeysAtEveryWidth() throws {
        for (width, landscape) in [(CGFloat(375), false), (440, false), (874, true)] {
            let keys = layout(.letters, width: width, landscape: landscape)
            for letter in 0..<26 {
                let area = try frame(.character(Letters.character(letter)), in: keys)
                let point = keys.gridPoint(CGPoint(x: area.midX, y: area.midY)), centre = KeyGrid.centre(of: letter)
                #expect(hypot(point.x - centre.x, point.y - centre.y) < 0.01)
                let back = keys.viewPoint(point)
                #expect(hypot(back.x - area.midX, back.y - area.midY) < 0.01)
            }
        }
    }
}
