import UIKit

/// The letter above the finger, and the row of accents of a held key: a rounded rectangle that
/// stands free above its key.
final class KeyPopover {
    let layer = CALayer()

    private let card = CALayer()
    private let chosen = CALayer()
    private var faces: [CALayer] = []

    init() {
        layer.isHidden = true
        layer.addSublayer(card)
        layer.addSublayer(chosen)
        card.cornerCurve = .continuous
        // Wide and soft.
        card.shadowColor = Tokens.Colors.barShadow.uiColor.cgColor
        card.shadowOpacity = 0.09
        card.shadowRadius = 12
        card.shadowOffset = CGSize(width: 0, height: 1)
        chosen.cornerRadius = Tokens.Size.accentRadius
        chosen.cornerCurve = .continuous
    }

    func hide() { layer.isHidden = true }

    func show(_ face: KeyFace, over key: KeyLayout.Key, in layout: KeyLayout, style: KeyStyle) {
        let frame = snapped(layout.popover(over: key), style)
        put(frame, radius: Tokens.Size.popoverRadius, style)
        chosen.isHidden = true
        // The lying keyboard has less room above its first row, so the letter shrinks with its card.
        let scale = min(1, frame.height / 64)
        setFaces(1)
        faces[0].show(face.inPopover(baseline: frame.height - 19.3 * scale, isLandscape: style.isLandscape, scale: scale),
                      in: frame, style: style)
        layer.isHidden = false
    }

    func show(_ options: KeyOptions, style: KeyStyle) {
        put(snapped(options.frame, style), radius: Tokens.Size.accentsRadius, style)
        chosen.isHidden = false
        chosen.backgroundColor = style.chosen
        chosen.frame = snapped(options.cell(options.chosen), style)
        setFaces(options.items.count)
        for (index, text) in options.items.enumerated() {
            let cell = snapped(options.cell(index), style)
            faces[index].show(KeyFace(choice: text, baseline: cell.height / 2 + KeyOptions.baseline), in: cell, style: style)
        }
        layer.isHidden = false
    }

    private func put(_ frame: CGRect, radius: CGFloat, _ style: KeyStyle) {
        card.frame = frame
        card.cornerRadius = radius
        card.backgroundColor = style.popover
        card.shadowPath = CGPath(roundedRect: card.bounds, cornerWidth: radius, cornerHeight: radius, transform: nil)
    }

    private func snapped(_ frame: CGRect, _ style: KeyStyle) -> CGRect {
        func snap(_ value: CGFloat) -> CGFloat { (value * style.scale).rounded() / style.scale }
        let left = snap(frame.minX), top = snap(frame.minY)
        return CGRect(x: left, y: top, width: snap(frame.maxX) - left, height: snap(frame.maxY) - top)
    }

    private func setFaces(_ count: Int) {
        while faces.count < count {
            let face = CALayer()
            layer.addSublayer(face)
            faces.append(face)
        }
        for (index, face) in faces.enumerated() { face.isHidden = index >= count }
    }
}
