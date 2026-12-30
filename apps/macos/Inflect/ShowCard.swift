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

    /// The words of the card end at `below`. `left` is where they begin, and `top` where Buddy does.
    init(_ show: FfiShow, images: [String: CGImage], below: CGFloat, top: CGFloat, left: CGFloat, width: CGFloat) {
        self.show = show
        let right = width - DesignTokens.Bar.buddyInset
        switch show {
        case .agenda(let agenda) where agenda.layout == .columns:
            parts = WeekParts(agenda, box: ShowLayout.wide(below: max(below, top + DesignTokens.Bar.buddySymbol + Space.gap), width: width))
        case .agenda(let agenda):
            parts = AgendaParts(agenda, box: CGRect(x: left, y: below, width: right - left, height: 0))
        case .board(let board):
            parts = BoardParts(board, column: CGRect(x: left, y: below, width: right - left, height: 0),
                               wide: ShowLayout.wide(below: max(below, top + DesignTokens.Bar.buddySymbol + Space.gap), width: width))
        case .weather(let weather):
            parts = WeatherParts(weather, box: ShowLayout.wide(below: max(below, top + DesignTokens.Bar.buddySymbol + Space.gap), width: width), left: left)
        case .pictures(let pictures):
            parts = PictureParts(PictureParts.items(pictures.all), source: pictures.source, images: images, box: ShowLayout.wide(below: max(below, top + DesignTokens.Bar.buddySymbol + Space.gap), width: width), left: left)
        case .dictations(let dictations):
            parts = DictationParts(dictations, box: CGRect(x: left, y: below, width: right - left, height: 0))
        case .files(let files):
            parts = FileParts(files, box: CGRect(x: left, y: below, width: right - left, height: 0))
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

        func ring(_ frame: CGRect, color: NSColor) {
            color.withAlphaComponent(color.alphaComponent * reveal(frame.maxY)).setStroke()
            let ring = NSBezierPath(ovalIn: place(frame).insetBy(dx: Space.hairline / 2, dy: Space.hairline / 2))
            ring.lineWidth = Space.hairline
            ring.stroke()
        }

        /// A line from one point to the next.
        func path(_ points: [CGPoint], color: NSColor) {
            guard let first = points.first else { return }
            color.withAlphaComponent(reveal(points.map(\.y).max() ?? first.y)).setStroke()
            let path = NSBezierPath()
            for (index, point) in points.enumerated() {
                let point = CGPoint(x: card.minX + point.x, y: card.maxY - point.y)
                if index == 0 { path.move(to: point) } else { path.line(to: point) }
            }
            path.lineWidth = Space.optical
            path.lineJoinStyle = .round
            path.stroke()
        }

        /// A part of a ring, clockwise from the top. `from` and `to` are parts of the whole way around.
        func arc(_ center: CGPoint, radius: CGFloat, from: Double, to: Double, width: CGFloat, color: NSColor, isRound: Bool = false) {
            guard to > from else { return }
            color.withAlphaComponent(color.alphaComponent * reveal(center.y + radius)).setStroke()
            turn(center, radius: radius, from: from, to: to, width: width, isRound: isRound).stroke()
        }

        private func turn(_ center: CGPoint, radius: CGFloat, from: Double, to: Double, width: CGFloat, isRound: Bool) -> NSBezierPath {
            let path = NSBezierPath()
            path.appendArc(withCenter: CGPoint(x: card.minX + center.x, y: card.maxY - center.y), radius: radius - width / 2,
                           startAngle: 90 - 360 * from, endAngle: 90 - 360 * min(to, from + 0.9999), clockwise: true)
            path.lineWidth = width
            path.lineCapStyle = isRound ? .round : .butt
            return path
        }

        /// The same in dots.
        func arc(_ center: CGPoint, radius: CGFloat, from: Double, to: Double, width: CGFloat, look: Dots.Look, plain: NSColor, isRound: Bool = false) {
            let frame = CGRect(x: center.x - radius, y: center.y - radius, width: 2 * radius, height: 2 * radius)
            guard to > from, let image = Dots.image(look, size: frame.size) else { return arc(center, radius: radius, from: from, to: to, width: width, color: plain, isRound: isRound) }
            let path = turn(center, radius: radius, from: from, to: to, width: width, isRound: isRound)
            dots(image, in: frame, inside: path.cgPath.copy(strokingWithWidth: width, lineCap: isRound ? .round : .butt, lineJoin: .round, miterLimit: 10))
        }

        /// A standing bar: round at its upper end alone.
        func column(_ frame: CGRect, _ color: NSColor, radius: CGFloat) {
            color.withAlphaComponent(color.alphaComponent * reveal(frame.maxY)).setFill()
            standing(frame, radius: radius).fill()
        }

        func column(_ frame: CGRect, look: Dots.Look, plain: NSColor, radius: CGFloat) {
            guard let image = Dots.image(look, size: frame.size) else { return column(frame, plain, radius: radius) }
            dots(image, in: frame, inside: standing(frame, radius: radius).cgPath)
        }

        private func standing(_ frame: CGRect, radius: CGFloat) -> NSBezierPath {
            let frame = place(frame), radius = min(radius, frame.width / 2, frame.height)
            let path = NSBezierPath()
            path.move(to: frame.origin)
            path.line(to: CGPoint(x: frame.minX, y: frame.maxY - radius))
            path.appendArc(withCenter: CGPoint(x: frame.minX + radius, y: frame.maxY - radius), radius: radius, startAngle: 180, endAngle: 90, clockwise: true)
            path.appendArc(withCenter: CGPoint(x: frame.maxX - radius, y: frame.maxY - radius), radius: radius, startAngle: 90, endAngle: 0, clockwise: true)
            path.line(to: CGPoint(x: frame.maxX, y: frame.minY))
            path.close()
            return path
        }

        func fill(_ frame: CGRect, look: Dots.Look, plain: NSColor, radius: CGFloat = 0) {
            guard let image = Dots.image(look, size: frame.size) else { return fill(frame, plain, radius: radius) }
            dots(image, in: frame, inside: CGPath(roundedRect: place(frame), cornerWidth: min(radius, frame.width / 2), cornerHeight: min(radius, frame.height / 2), transform: nil))
        }

        /// Its cells stay whole: what is too much at the right and at the foot is cut off with the shape.
        private func dots(_ image: CGImage, in frame: CGRect, inside shape: CGPath) {
            let whole = place(CGRect(x: frame.minX, y: frame.minY, width: CGFloat(image.width) * Dither.cell, height: CGFloat(image.height) * Dither.cell))
            context.saveGState()
            context.addPath(shape)
            context.clip()
            context.interpolationQuality = .none
            context.setAlpha(reveal(frame.maxY))
            context.draw(image, in: whole)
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
    static let figure = NSFont.monospacedDigitSystemFont(ofSize: TypeSize.section, weight: .semibold)
    static let large = NSFont.monospacedDigitSystemFont(ofSize: TypeSize.page, weight: .semibold)

    /// `text` on as many lines at most. The last ends in an ellipsis when it is drawn too long. A word that is longer than a
    /// line is parted between two of its syllables.
    static func lines(_ text: String, width: CGFloat, font: NSFont, most: Int) -> [String] {
        let typesetter = CTTypesetterCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: font]))
        let whole = text as NSString
        var lines: [String] = [], start = 0
        while start < whole.length {
            var count = lines.count + 1 < most ? max(1, CTTypesetterSuggestLineBreak(typesetter, start, width)) : whole.length - start
            var hyphen = ""
            if start + count < whole.length, let end = syllable(whole, from: start, to: start + count) { (count, hyphen) = (end - start, "-") }
            lines.append(whole.substring(with: NSRange(location: start, length: count)).trimmingCharacters(in: .whitespaces) + hyphen)
            start += count
        }
        return lines
    }

    /// Where the word on the line from `start` may be parted, if the line ends at `end` in the middle of its letters.
    private static func syllable(_ text: NSString, from start: Int, to end: Int) -> Int? {
        let around = text.substring(with: NSRange(location: end - 1, length: 2))
        guard around.unicodeScalars.allSatisfy(CharacterSet.letters.contains) else { return nil }
        for locale in [Locale.current, Locale(identifier: "en_US")] where CFStringIsHyphenationAvailableForLocale(locale as CFLocale) {
            let found = CFStringGetHyphenationLocationBeforeIndex(text, end, CFRange(location: start, length: text.length - start), 0, locale as CFLocale, nil)
            if found != kCFNotFound, found > start + 1 { return found }
        }
        return nil
    }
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
        case .board: "square.grid.2x2.fill"
        case .files: "doc.fill"
        }
    }
}
