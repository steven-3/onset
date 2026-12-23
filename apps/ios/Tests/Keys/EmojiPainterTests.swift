import CoreGraphics
import Foundation
import Testing
@testable import Onset

struct EmojiPainterTests {
    /// The part of the picture with something in it, in pixels from the lower left.
    private func ink(_ picture: CGImage) throws -> CGRect {
        let data = try #require(picture.dataProvider?.data) as Data
        var box = CGRect.null
        for y in 0..<picture.height {
            for x in 0..<picture.width where data[y * picture.bytesPerRow + x * 4 + 3] > 8 {
                box = box.union(CGRect(x: x, y: picture.height - 1 - y, width: 1, height: 1))
            }
        }
        return box
    }

    @Test func anEmojiStandsInTheMiddleOfItsSquare() throws {
        let painter = EmojiPainter(size: 32, side: 44, scale: 3)
        for emoji in ["😂", "👍🏿", "👨‍👩‍👧", "🏴‍☠️"] {
            let picture = try #require(painter.picture(of: emoji)), box = try ink(picture)
            #expect(picture.width == 132 && picture.height == 132)
            #expect(box.width > 80 && box.minX > 0 && box.maxX < 132 && box.minY > 0 && box.maxY < 132, "\(emoji) \(box)")
            #expect(abs(box.midX - 66) < 4 && abs(box.midY - 66) < 8, "\(emoji) \(box)")
        }
    }

    /// The font is opened anew on the way, and must draw the same.
    @Test func theHundredAndFirstLooksLikeTheFirst() throws {
        let painter = EmojiPainter(size: 32, side: 44, scale: 2)
        let first = try #require(painter.picture(of: "😂")?.dataProvider?.data) as Data
        for _ in 1..<EmojiPainter.picturesPerFont { _ = painter.picture(of: "🍏") }
        let later = try #require(painter.picture(of: "😂")?.dataProvider?.data) as Data
        #expect(first == later)
        #expect(try #require(painter.picture(of: "🍏")?.dataProvider?.data) as Data != first)
    }
}
