import CoreGraphics
import Testing
@testable import Onset

@Suite struct KeyLayoutTests {
    private static let widths: [CGFloat] = [320, 375, 390, 402, 430, 440, 744, 1024]
    private static let lyingWidths: [CGFloat] = [568, 667, 844, 874, 956]
    private static let layers: [KeyLayer] = [.compact, .letters, .numbers, .symbols]

    private func layout(_ layer: KeyLayer, width: CGFloat = 402, landscape: Bool = false, globe: Bool = false,
                        extra: CGFloat = 0) -> KeyLayout {
        KeyLayout(layer, in: .init(size: CGSize(width: width, height: KeyLayout.height(for: layer, isLandscape: landscape) + extra),
                                   sideInset: landscape ? 62 : 0, isLandscape: landscape, showsGlobe: globe))
    }

    private func frame(_ kind: KeyKind, in layout: KeyLayout) throws -> CGRect {
        layout.keys[try #require(layout.index(of: kind))].frame
    }

    @Test func fullKeysStandWhereTheDesignPutsThemAt402() throws {
        let keys = layout(.letters)
        let q = try frame(.character("q"), in: keys)
        #expect(abs(q.minX - 6.8) < 0.01 && abs(q.width - 32.8) < 0.05 && q.minY == 56 && q.height == 43)
        #expect(try frame(.character("a"), in: keys).minY == 110)
        #expect(try frame(.shift, in: keys).minY == 164)
        let space = try frame(.space, in: keys)
        #expect(space.minY == 218 && abs(space.minX - 109.8) < 0.2)
        #expect(abs(try frame(.returnKey, in: keys).width - 92) < 0.1)
        #expect(abs(try frame(.layer(.numbers), in: keys).width - 44.8) < 0.1)
    }

    @Test func compactKeysStandWhereTheDesignPutsThemAt402() throws {
        let keys = layout(.compact)
        #expect(try frame(.layer(.numbers), in: keys).minY == 63)
        #expect(try frame(.space, in: keys).minY == 117)
        #expect(abs(try frame(.character("?"), in: keys).width - 48.6) < 0.1)
        #expect(abs(try frame(.resize(.full), in: keys).width - 92) < 0.1)
        #expect(abs(keys.top - 57.5) < 0.1)
    }

    /// The third row of the numbers is Compact’s first one, in the same place on the screen.
    @Test func punctuationDoesNotMoveBetweenCompactAndNumbers() throws {
        let compact = layout(.compact), numbers = layout(.numbers)
        for mark in ".,?!’" {
            let a = try frame(.character(String(mark)), in: compact), b = try frame(.character(String(mark)), in: numbers)
            #expect(abs(a.minX - b.minX) < 0.01 && abs((KeyLayout.height(for: .compact, isLandscape: false) - a.minY)
                    - (KeyLayout.height(for: .numbers, isLandscape: false) - b.minY)) < 0.01)
        }
    }

    /// Every point below the bar has exactly one key, at every width, upright and lying down.
    @Test(arguments: [KeyLayer.compact, .letters, .numbers, .symbols]) func touchAreasHaveNoGapsAndNoOverlaps(_ layer: KeyLayer) {
        for landscape in [false, true] {
            for width in landscape ? Self.lyingWidths : Self.widths {
                for globe in [false, true] {
                    let keys = layout(layer, width: width, landscape: landscape, globe: globe)
                    let height = KeyLayout.height(for: layer, isLandscape: landscape)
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
        #expect(keys.index(at: CGPoint(x: 380, y: 50)) == nil)
        #expect(keys.index(at: CGPoint(x: 380, y: 51)).map { keys.keys[$0].kind } == .character("p"))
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
        let keys = layout(.letters, width: 1024)
        let q = try frame(.character("q"), in: keys), p = try frame(.character("p"), in: keys)
        #expect(abs(q.minX + p.maxX - 1024) < 0.01 && p.maxX - q.minX < 620)
    }

    /// The decoder and the drawing agree on where the letters are, at any width.
    @Test func lettersHaveTheSamePlaceInKeysAtEveryWidth() throws {
        for (width, landscape) in [(CGFloat(375), false), (440, false), (874, true)] {
            let keys = layout(.letters, width: width, landscape: landscape)
            for letter in 0..<26 {
                let area = try frame(.character(Letters.character(letter)), in: keys)
                let point = keys.gridPoint(CGPoint(x: area.midX, y: area.midY)), centre = KeyGrid.centre(of: letter)
                #expect(hypot(point.x - centre.x, point.y - centre.y) < 0.001)
                let back = keys.viewPoint(point)
                #expect(hypot(back.x - area.midX, back.y - area.midY) < 0.001)
            }
        }
    }
}
