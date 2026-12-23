import CoreGraphics
import Testing
@testable import Onset

@Suite struct TrailShapeTests {
    /// A finger going right at 200 points a second, seen every 8 ms.
    private let line = (0...50).map { SwipePoint(x: CGFloat($0) * 1.6, y: 100, time: 5 + Double($0) * 0.008) }
    private func path(at now: Double, _ points: [SwipePoint]? = nil) -> CGPath? {
        TrailShape.path(points ?? line, at: now) { CGPoint(x: $0.x, y: $0.y) }
    }

    @Test func itIsWideAtTheFingerAndShrinksWithTime() throws {
        let now = line.last!.time, shape = try #require(path(at: now))
        #expect(abs(shape.boundingBoxOfPath.height - 20) < 0.5)
        #expect(abs(shape.boundingBoxOfPath.maxX - 90) < 0.5)
        // 0.36 s at that speed are 72 points.
        #expect(abs(shape.boundingBoxOfPath.minX - 8) < 2)
        // Half way back it is half as wide.
        #expect(shape.contains(CGPoint(x: 44, y: 104)) && !shape.contains(CGPoint(x: 44, y: 107)))
    }

    @Test func itRunsOutWhenTheFingerRestsOrIsGone() throws {
        let end = line.last!.time
        let later = try #require(path(at: end + 0.18))
        #expect(abs(later.boundingBoxOfPath.height - 10) < 0.5)
        #expect(path(at: end + 0.37) == nil)
        #expect(path(at: 5, []) == nil)
    }

    @Test func afterTheLiftItGoesSlower() {
        #expect(TrailShape.clock(7, lifted: nil) == 7 && TrailShape.clock(7, lifted: 8) == 7)
        #expect(path(at: TrailShape.clock(5.9, lifted: 5.4)) != nil)
        #expect(path(at: TrailShape.clock(6.01, lifted: 5.4)) == nil)
    }

    /// Over itself it is no darker and has no holes.
    @Test func aCornerIsFilledOnce() throws {
        let back = line + line.reversed().enumerated().map { SwipePoint(x: $0.element.x, y: 104, time: line.last!.time + Double($0.offset) * 0.002) }
        let shape = try #require(path(at: back.last!.time, back))
        for x in stride(from: CGFloat(20), to: 76, by: 4) { #expect(shape.contains(CGPoint(x: x, y: 104))) }
    }

    @Test func aSlipLooksLikeATapUntilTheFingerIsAwayFromItsKey() {
        let touches = KeyTouches(.letters, in: .init(size: CGSize(width: 402, height: Tokens.Size.fullHeight)))
        let g = touches.layout.index(of: .character("g"))!, frame = touches.layout.keys[g].frame
        touches.began(1, at: CGPoint(x: frame.midX, y: frame.midY), time: 0)
        var look: KeyLook { touches.look.whileSlipping(touches.path, in: touches.layout) }
        for way in [CGFloat(8), 16, 24, 29] {
            touches.moved(1, to: CGPoint(x: frame.midX + way, y: frame.midY), time: way / 1000)
            #expect(look.popover == g && look.pressed == [g] && !look.isSwiping)
        }
        for way in [CGFloat(34), 60, 20] {
            touches.moved(1, to: CGPoint(x: frame.midX + way, y: frame.midY), time: 0.1)
            #expect(look.popover == nil && look.pressed.isEmpty && look.isSwiping)
        }
        touches.ended(1, at: CGPoint(x: frame.midX, y: frame.midY), time: 0.2)
        #expect(look == KeyLook())
    }
}
