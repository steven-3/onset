import AppKit
import InflectCore

/// What a card of Buddy shows below its title: where its parts stand, from the top left corner of the card, and what a
/// click on them does. blood/engine/helper/ask/show.blood decides what it is.
struct ShowLayout {
    /// A part that opens something.
    struct Spot {
        let frame: CGRect
        let action: PillView.Action
        /// For VoiceOver, and the tooltip.
        let name: String
    }

    let show: FfiShow
    /// The whole card.
    let height: CGFloat
    private(set) var spots: [Spot] = []
    /// All of it in words, for VoiceOver.
    let spoken: String
    private let parts: any ShownParts

    /// `lines` stand between the title and this. `left` is where the words of the card begin.
    init(_ show: FfiShow, images: [String: CGImage], lines: Int, top: CGFloat, left: CGFloat, width: CGFloat) {
        self.show = show
        let below = top + AlertLayout.content(lines, buttons: false) + Space.inset
        let right = width - DesignTokens.Bar.buddyInset
        switch show {
        case .agenda(let agenda):
            parts = AgendaParts(agenda, box: CGRect(x: left, y: below, width: right - left, height: 0))
        case .weather(let weather):
            parts = WeatherParts(weather, box: ShowLayout.wide(below: max(below, top + DesignTokens.Bar.buddySymbol + Space.gap), width: width), left: left)
        case .pictures(let pictures):
            parts = PictureParts(PictureParts.items(pictures.all), source: pictures.source, images: images, box: ShowLayout.wide(below: max(below, top + DesignTokens.Bar.buddySymbol + Space.gap), width: width), left: left)
        case .dictations(let dictations):
            parts = DictationParts(dictations, box: CGRect(x: left, y: below, width: right - left, height: 0))
        case .mac(let mac):
            parts = MacParts(mac, box: CGRect(x: left, y: below, width: right - left, height: 0))
        case .map(let map):
            parts = MapParts(map, images: images, box: ShowLayout.wide(below: max(below, top + DesignTokens.Bar.buddySymbol + Space.gap), width: width))
        case .brief(let brief):
            parts = BriefParts(brief, box: CGRect(x: left, y: below, width: right - left, height: 0))
        case .shot(let shot):
            parts = PictureParts([PictureParts.item(shot)], images: images, box: ShowLayout.wide(below: max(below, top + DesignTokens.Bar.buddySymbol + Space.gap), width: width), left: left)
        }
        spots = parts.spots
        spoken = parts.spoken
        height = max(parts.bottom, top + DesignTokens.Bar.buddySymbol) + AlertLayout.pad
    }

    /// From one side of the card to the other, below Buddy.
    private static func wide(below top: CGFloat, width: CGFloat) -> CGRect {
        CGRect(x: DesignTokens.Bar.buddyInset, y: top, width: width - 2 * DesignTokens.Bar.buddyInset, height: 0)
    }

    func controls(in card: CGRect) -> [PillView.Control] {
        spots.map { PillView.Control(name: $0.name, action: $0.action, frame: Self.turned($0.frame, in: card), row: true) }
    }

    /// `lit` is what the pointer is on, and `copied` says that a click on it copied something a moment ago. `reveal` tells how much of a part shows whose lower edge is there, while the card opens.
    func draw(in card: CGRect, lit: PillView.Action?, copied: Bool, reveal: @escaping (CGFloat) -> CGFloat) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        parts.draw(Canvas(card: card, context: context, copied: copied, reveal: reveal), lit: lit)
    }

    /// AppKit counts from the bottom.
    static func turned(_ frame: CGRect, in card: CGRect) -> CGRect {
        CGRect(x: card.minX + frame.minX, y: card.maxY - frame.maxY, width: frame.width, height: frame.height)
    }

    /// Draws at places that count from the top left corner of the card.
    struct Canvas {
        let card: CGRect
        let context: CGContext
        let copied: Bool
        let reveal: (CGFloat) -> CGFloat

        func place(_ frame: CGRect) -> CGRect { ShowLayout.turned(frame, in: card) }

        /// One line whose middle is at `middle`, cut where it is too long.
        func text(_ words: String, x: CGFloat, width: CGFloat, middle: CGFloat, font: NSFont = ShowType.line, color: NSColor = Ink.barText,
                  align: NSTextAlignment = .left) {
            guard !words.isEmpty, width > 0 else { return }
            let opacity = reveal(middle + font.pointSize / 2)
            let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color.withAlphaComponent(color.alphaComponent * opacity)]
            var line = CTLineCreateWithAttributedString(NSAttributedString(string: words, attributes: attributes))
            var length = CTLineGetTypographicBounds(line, nil, nil, nil)
            if length > width {
                let token = CTLineCreateWithAttributedString(NSAttributedString(string: "…", attributes: attributes))
                line = CTLineCreateTruncatedLine(line, width, .end, token) ?? line
                length = CTLineGetTypographicBounds(line, nil, nil, nil)
            }
            let start = switch align {
            case .center: x + (width - length) / 2
            case .right: x + width - length
            default: x
            }
            context.textMatrix = .identity
            context.textPosition = CGPoint(x: card.minX + start, y: round(card.maxY - middle - (font.ascender + font.descender) / 2))
            CTLineDraw(line, context)
        }

        /// One that was broken and has its fonts and colors already.
        func line(_ line: CTLine, x: CGFloat, middle: CGFloat, font: NSFont) {
            context.saveGState()
            context.setAlpha(reveal(middle + font.pointSize / 2))
            context.textMatrix = .identity
            context.textPosition = CGPoint(x: card.minX + x, y: round(card.maxY - middle - (font.ascender + font.descender) / 2))
            CTLineDraw(line, context)
            context.restoreGState()
        }

        func symbol(_ name: String, at center: CGPoint, fit: CGFloat, color: NSColor) {
            context.saveGState()
            context.setAlpha(reveal(center.y + fit / 2))
            Glyphs.draw(name, color: color, at: CGPoint(x: card.minX + center.x, y: card.maxY - center.y), fit: fit)
            context.restoreGState()
        }

        /// A picture of whole cells, see `Dither`.
        func dots(_ image: CGImage, in frame: CGRect) {
            context.saveGState()
            context.interpolationQuality = .none
            context.setAlpha(reveal(frame.maxY))
            context.draw(image, in: place(frame))
            context.restoreGState()
        }

        /// Fills the frame with the middle of the picture.
        func picture(_ image: CGImage, in frame: CGRect, radius: CGFloat, lit: Bool) {
            let frame = place(frame), scale = max(frame.width / CGFloat(image.width), frame.height / CGFloat(image.height))
            let size = CGSize(width: CGFloat(image.width) * scale, height: CGFloat(image.height) * scale)
            let shape = NSBezierPath(roundedRect: frame, xRadius: radius, yRadius: radius)
            context.saveGState()
            context.setAlpha(reveal(card.maxY - frame.minY))
            shape.addClip()
            context.interpolationQuality = .high
            context.draw(image, in: CGRect(x: frame.midX - size.width / 2, y: frame.midY - size.height / 2, width: size.width, height: size.height))
            context.restoreGState()
            Ink.barText.withAlphaComponent((lit ? 0.75 : 0.14) * reveal(card.maxY - frame.minY)).setStroke()
            let edge = NSBezierPath(roundedRect: frame.insetBy(dx: 0.5, dy: 0.5), xRadius: radius, yRadius: radius)
            edge.lineWidth = Space.hairline
            edge.stroke()
        }

        func fill(_ frame: CGRect, _ color: NSColor, radius: CGFloat = 0) {
            color.withAlphaComponent(color.alphaComponent * reveal(frame.maxY)).setFill()
            NSBezierPath(roundedRect: place(frame), xRadius: radius, yRadius: radius).fill()
        }
    }
}

enum ShowType {
    static let line = NSFont.monospacedDigitSystemFont(ofSize: TypeSize.control, weight: .regular)
    static let strong = NSFont.monospacedDigitSystemFont(ofSize: TypeSize.control, weight: .semibold)
    static let small = NSFont.monospacedDigitSystemFont(ofSize: TypeSize.small, weight: .regular)
    static let mark = NSFont.monospacedDigitSystemFont(ofSize: TypeSize.small, weight: .bold)
    static let large = NSFont.monospacedDigitSystemFont(ofSize: TypeSize.page, weight: .semibold)
}

/// One kind of picture on a card.
protocol ShownParts {
    /// Where it ends.
    var bottom: CGFloat { get }
    var spots: [ShowLayout.Spot] { get }
    var spoken: String { get }
    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?)
}

extension FfiShow {
    /// In the header, where no app says what the card is about.
    var symbol: String {
        switch self {
        case .agenda(let agenda): agenda.picks ? "checklist" : "calendar"
        case .weather: "cloud.sun.fill"
        case .pictures: "photo.fill"
        case .map: "map.fill"
        case .shot: "camera.fill"
        case .dictations: "text.quote"
        case .mac(let mac): mac.symbol
        case .brief: "sun.horizon.fill"
        }
    }
}
