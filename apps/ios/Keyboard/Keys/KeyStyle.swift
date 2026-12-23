import CoreText
import UIKit

/// The colours and pictures of the keys for one appearance.
struct KeyStyle {
    let popover: CGColor
    let chosen: CGColor
    let isLandscape: Bool
    let scale: CGFloat
    private let look: Look
    private let traits: UITraitCollection

    private struct Look: Hashable {
        var isDark: Bool, isBold: Bool
        var scale: CGFloat
    }

    init(traits: UITraitCollection, isLandscape: Bool) {
        self.traits = traits
        self.isLandscape = isLandscape
        scale = max(1, traits.displayScale)
        popover = Tokens.Colors.keyPopover.uiColor.resolvedColor(with: traits).cgColor
        chosen = Tokens.Colors.accentChosen.uiColor.resolvedColor(with: traits).cgColor
        look = Look(isDark: traits.userInterfaceStyle == .dark, isBold: traits.legibilityWeight == .bold, scale: scale)
    }

    /// Popovers are for fingers that hide the key, which an iPad’s keys are too large for.
    var hasPopovers: Bool { traits.userInterfaceIdiom != .pad }

    func fill(_ plate: KeyFace.Plate, isPressed: Bool) -> CGColor {
        let color: Tokens.ColorPair = switch (plate, isPressed) {
        case (.off, _): Tokens.Colors.returnOff
        case (.main, false): Tokens.Colors.returnMain
        case (.mainHeld, _), (_, false): Tokens.Colors.key
        case (.letter, true) where hasPopovers: Tokens.Colors.letterPressed
        case (_, true): Tokens.Colors.keyPressed
        }
        return color.uiColor.resolvedColor(with: traits).cgColor
    }

    struct Picture {
        var image: CGImage
        /// In the key, on whole pixels.
        var frame: CGRect
    }

    private struct Entry: Hashable {
        var face: KeyFace
        var look: Look
        var width: CGFloat, height: CGFloat
    }
    private static var pictures: [Entry: Picture] = [:]

    /// The face as a small picture for a key of this size, drawn once. A letter hardly ever stands on
    /// whole pixels, and moving a finished picture between them would blur it.
    func picture(of face: KeyFace, in size: CGSize) -> Picture? {
        let entry = Entry(face: face, look: look, width: size.width, height: size.height)
        if let picture = Self.pictures[entry] { return picture }
        // Two appearances of every layer are about 200.
        if Self.pictures.count > 250 { Self.pictures.removeAll() }
        guard let picture = draw(face, in: size) else { return nil }
        Self.pictures[entry] = picture
        return picture
    }

    private func draw(_ face: KeyFace, in size: CGSize) -> Picture? {
        let color = face.isOff ? Tokens.Colors.symbolOff.uiColor : face.plate == .main ? .white : .label
        let ink = color.resolvedColor(with: traits)
        switch face.content {
        case .nothing:
            return nil
        case .marks:
            // Where Apple’s bars stand, from the middle of its key.
            let origin = CGPoint(x: size.width / 2 + (isLandscape ? 0.33 : 0), y: isLandscape ? 14.87 : 20.87)
            let bars = Self.marks.map { $0.offsetBy(dx: origin.x, dy: origin.y) }
            return paint(bars.reduce(.null) { $0.union($1) }) { context in
                context.setFillColor(ink.cgColor)
                bars.forEach(context.fill)
            }
        case .grin:
            // Lying down everything on a key is a little smaller.
            let grow = face.size / 19, middle = CGPoint(x: size.width / 2 + 0.17, y: size.height / 2 + face.drop)
            let place = CGAffineTransform(translationX: middle.x, y: middle.y).scaledBy(x: grow, y: grow)
            // An outline on a light key and filled on a dark one, as Apple’s.
            return paint(CGRect(x: -9.5, y: -9.5, width: 19, height: 19).applying(place)) { context in
                context.concatenate(place)
                context.setFillColor(ink.cgColor)
                context.addPath(Self.grin(isFilled: look.isDark))
                context.fillPath(using: .evenOdd)
            }
        case .symbol(let name):
            let weight = look.isBold ? UIImage.SymbolWeight.semibold : face.isLight ? .light : .regular
            let configuration = UIImage.SymbolConfiguration(pointSize: face.size, weight: weight)
            guard let symbol = UIImage(systemName: name, withConfiguration: configuration)?
                .withTintColor(ink, renderingMode: .alwaysOriginal) else { return nil }
            let width = symbol.size.width * face.stretch, height = symbol.size.height
            // Off whole pixels it would be blurred.
            func snap(_ value: CGFloat) -> CGFloat { (value * scale).rounded() / scale }
            let place = CGRect(x: snap((size.width - width) / 2 + face.nudge), y: snap((size.height - height) / 2 + face.drop),
                               width: width, height: height)
            return paint(place) { _ in symbol.draw(in: place) }
        case .text(let text):
            let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [
                .font: KeyFont.font(size: face.size, isLight: face.isLight, isBold: look.isBold), .foregroundColor: ink,
            ]))
            // As wide as Apple’s labels, which take whole pixels.
            let width = (CTLineGetTypographicBounds(line, nil, nil, nil) * face.stretch * scale).rounded(.up) / scale
            let pen = CGPoint(x: (size.width - width) / 2 + face.nudge, y: face.baseline)
            let shape = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
            return paint(CGRect(x: pen.x + shape.minX * face.stretch, y: pen.y - shape.maxY,
                                width: shape.width * face.stretch, height: shape.height)) { context in
                context.setAllowsFontSubpixelPositioning(true)
                context.setShouldSubpixelPositionFonts(true)
                context.setAllowsFontSubpixelQuantization(false)
                context.setShouldSubpixelQuantizeFonts(false)
                context.textMatrix = CGAffineTransform(scaleX: face.stretch, y: -1)
                context.textPosition = pen
                CTLineDraw(line, context)
            }
        }
    }

    /// `area` is what gets drawn on, in the key.
    private func paint(_ area: CGRect, _ draw: (CGContext) -> Void) -> Picture? {
        func pixels(_ value: CGFloat, _ rule: FloatingPointRoundingRule) -> CGFloat { (value * scale).rounded(rule) / scale }
        let left = pixels(area.minX, .down) - 1, top = pixels(area.minY, .down) - 1
        let frame = CGRect(x: left, y: top, width: pixels(area.maxX, .up) + 1 - left, height: pixels(area.maxY, .up) + 1 - top)
        let format = UIGraphicsImageRendererFormat()
        format.scale = scale
        format.preferredRange = .standard
        let image = UIGraphicsImageRenderer(size: frame.size, format: format).image {
            $0.cgContext.translateBy(x: -left, y: -top)
            draw($0.cgContext)
        }
        return image.cgImage.map { Picture(image: $0, frame: frame) }
    }

    /// A laughing face around the middle, for the even-odd rule: what lies in it twice is a hole.
    private static func grin(isFilled: Bool) -> CGPath {
        let path = CGMutablePath()
        path.addEllipse(in: CGRect(x: -9.5, y: -9.5, width: 19, height: 19))
        if !isFilled { path.addEllipse(in: CGRect(x: -7.86, y: -7.86, width: 15.72, height: 15.72)) }
        for x in [-2.75, 2.75] { path.addEllipse(in: CGRect(x: x - 1.15, y: -3.5, width: 2.3, height: 2.74)) }
        path.move(to: CGPoint(x: -6.13, y: 0.57))
        path.addQuadCurve(to: CGPoint(x: 6.13, y: 0.57), control: CGPoint(x: 0, y: 2.45))
        path.addCurve(to: CGPoint(x: 0, y: 6.49), control1: CGPoint(x: 5.95, y: 3.9), control2: CGPoint(x: 3.4, y: 6.49))
        path.addCurve(to: CGPoint(x: -6.13, y: 0.57), control1: CGPoint(x: -3.4, y: 6.49), control2: CGPoint(x: -5.95, y: 3.9))
        path.closeSubpath()
        // The teeth.
        path.move(to: CGPoint(x: -5.15, y: 1.6))
        path.addQuadCurve(to: CGPoint(x: 5.15, y: 1.6), control: CGPoint(x: 0, y: 3.28))
        path.addLine(to: CGPoint(x: 4.8, y: 3.1))
        path.addQuadCurve(to: CGPoint(x: -4.8, y: 3.1), control: CGPoint(x: 0, y: 3.98))
        path.closeSubpath()
        return path
    }

    /// “#+=”.
    private static let marks = [
        CGRect(x: -11.11, y: -3.42, width: 1.05, height: 6.9), CGRect(x: -8.22, y: -3.42, width: 1.05, height: 6.9),
        CGRect(x: -12.67, y: -1.87, width: 7, height: 1.03), CGRect(x: -12.67, y: 1.08, width: 7, height: 1.03),
        CGRect(x: -1.06, y: -3.74, width: 1.22, height: 7.49), CGRect(x: -4, y: -0.64, width: 7.12, height: 1.2),
        CGRect(x: 4.67, y: -2.12, width: 6.33, height: 1.2), CGRect(x: 4.67, y: 0.69, width: 6.33, height: 1.15),
    ]
}
