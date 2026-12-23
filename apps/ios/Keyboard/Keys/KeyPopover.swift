import UIKit

/// The letter above the finger, and the row of accents of a held key.
final class KeyPopover {
    let layer = CALayer()

    private let balloon = CAShapeLayer()
    private let chosen = CALayer()
    private var faces: [CALayer] = []

    init() {
        layer.isHidden = true
        layer.addSublayer(balloon)
        layer.addSublayer(chosen)
        balloon.shadowColor = Tokens.Colors.barShadow.uiColor.cgColor
        balloon.shadowOpacity = 0.22
        balloon.shadowRadius = 5
        balloon.shadowOffset = CGSize(width: 0, height: 1)
        chosen.cornerRadius = Tokens.Radius.control
        chosen.cornerCurve = .continuous
    }

    func hide() { layer.isHidden = true }

    func show(_ face: KeyFace, over key: CGRect, in width: CGFloat, style: KeyStyle) {
        let head = Self.head(over: key, in: width)
        balloon.path = Self.balloon(head: head, key: key, radius: style.radius)
        balloon.shadowPath = balloon.path
        balloon.fillColor = style.popover
        chosen.isHidden = true
        var large = face
        large.size = min(34, head.height * 0.68)
        setFaces(1)
        place(faces[0], style.picture(of: large), in: head)
        layer.isHidden = false
    }

    func show(_ options: KeyOptions, style: KeyStyle) {
        balloon.path = CGPath(roundedRect: options.frame, cornerWidth: Tokens.Radius.menu, cornerHeight: Tokens.Radius.menu, transform: nil)
        balloon.shadowPath = balloon.path
        balloon.fillColor = style.popover
        func cell(_ index: Int) -> CGRect {
            CGRect(x: options.frame.minX + CGFloat(index) * options.cellWidth, y: options.frame.minY,
                   width: options.cellWidth, height: options.frame.height)
        }
        chosen.isHidden = false
        chosen.backgroundColor = style.label.cgColor
        chosen.frame = cell(options.chosen).insetBy(dx: 2, dy: 4)
        setFaces(options.items.count)
        for (index, text) in options.items.enumerated() {
            place(faces[index], style.picture(of: KeyFace(text: text, size: 23), isInverse: index == options.chosen),
                  in: cell(index))
        }
        layer.isHidden = false
    }

    private func setFaces(_ count: Int) {
        while faces.count < count {
            let face = CALayer()
            layer.addSublayer(face)
            faces.append(face)
        }
        for (index, face) in faces.enumerated() { face.isHidden = index >= count }
    }

    /// Above the key, but inside our view: iOS cuts off what stands outside a keyboard.
    static func head(over key: CGRect, in width: CGFloat) -> CGRect {
        let grow: CGFloat = key.width > 60 ? 0 : 9
        let top = max(1, key.minY - 53)
        let left = max(2, key.minX - grow), right = min(width - 2, key.maxX + grow)
        return CGRect(x: left, y: top, width: right - left, height: key.minY - 5 - top)
    }

    /// A head that narrows into the key it belongs to.
    static func balloon(head: CGRect, key: CGRect, radius: CGFloat) -> CGPath {
        let path = CGMutablePath()
        let round = min(Tokens.Radius.menu, head.height / 2), neck = key.minY + 9
        path.move(to: CGPoint(x: head.minX, y: head.maxY - round))
        path.addArc(tangent1End: CGPoint(x: head.minX, y: head.minY), tangent2End: CGPoint(x: head.midX, y: head.minY), radius: round)
        path.addArc(tangent1End: CGPoint(x: head.maxX, y: head.minY), tangent2End: CGPoint(x: head.maxX, y: head.midY), radius: round)
        path.addLine(to: CGPoint(x: head.maxX, y: head.maxY - round))
        path.addCurve(to: CGPoint(x: key.maxX, y: neck), control1: CGPoint(x: head.maxX, y: head.maxY),
                      control2: CGPoint(x: key.maxX, y: head.maxY))
        path.addArc(tangent1End: CGPoint(x: key.maxX, y: key.maxY), tangent2End: CGPoint(x: key.midX, y: key.maxY), radius: radius)
        path.addArc(tangent1End: CGPoint(x: key.minX, y: key.maxY), tangent2End: CGPoint(x: key.minX, y: key.midY), radius: radius)
        path.addLine(to: CGPoint(x: key.minX, y: neck))
        path.addCurve(to: CGPoint(x: head.minX, y: head.maxY - round), control1: CGPoint(x: key.minX, y: head.maxY),
                      control2: CGPoint(x: head.minX, y: head.maxY))
        path.closeSubpath()
        return path
    }
}
