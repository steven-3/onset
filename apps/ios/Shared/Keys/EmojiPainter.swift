import CoreGraphics
import CoreText
import Foundation

/// Draws single emoji, and gives the memory back.
///
/// A label would do, but iOS keeps the picture of every emoji a font has drawn for as long as the
/// font lives. After scrolling through all of them the keyboard used 114 MB, and iOS ends one at
/// about 60. So this has the font for itself and opens it anew after every hundred pictures.
final class EmojiPainter {
    static let picturesPerFont = 100

    private let pixelSize: CGFloat
    /// So that a face stands in the middle.
    private var baseline: CGFloat = 0
    private let file: URL?
    private var font: CTFont
    private var drawn = 0
    private let page: CGContext?

    /// Points: the size of the font, and the square around each emoji.
    init(size: CGFloat, side: CGFloat, scale: CGFloat) {
        pixelSize = size * scale
        let shared = CTFontCreateWithName("AppleColorEmoji" as CFString, pixelSize, nil)
        file = CTFontCopyAttribute(shared, kCTFontURLAttribute) as? URL
        font = shared
        let pixels = Int((side * scale).rounded())
        page = CGContext(
            data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpace(name: CGColorSpace.displayP3)!,
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        openFont()
        baseline = CGFloat(pixels) / 2 - CTLineGetImageBounds(line("😀"), page).midY
    }

    func picture(of text: String) -> CGImage? {
        guard let page else { return nil }
        if drawn == Self.picturesPerFont { openFont() }
        drawn += 1
        let line = line(text)
        page.clear(CGRect(x: 0, y: 0, width: page.width, height: page.height))
        let width = CTLineGetTypographicBounds(line, nil, nil, nil)
        page.textPosition = CGPoint(x: (CGFloat(page.width) - width) / 2, y: baseline)
        CTLineDraw(line, page)
        return page.makeImage()
    }

    private func line(_ text: String) -> CTLine {
        CTLineCreateWithAttributedString(NSAttributedString(
            string: text, attributes: [NSAttributedString.Key(kCTFontAttributeName as String): font]))
    }

    /// From its file, because the font iOS hands out is the same one every time.
    private func openFont() {
        drawn = 0
        guard let file, let data = CGDataProvider(url: file as CFURL), let own = CGFont(data) else { return }
        font = CTFontCreateWithGraphicsFont(own, pixelSize, nil, nil)
    }
}
