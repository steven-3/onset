import UIKit

/// The resting keys: a plate and a face for each, as plain layers.
final class KeyPlates {
    let layer = CALayer()

    private var plates: [CALayer] = []
    private var faces: [CALayer] = []
    private var pressed: Set<Int> = []
    private var style: KeyStyle?

    func show(_ layout: KeyLayout, faces wanted: [KeyFace], pressed: Set<Int>, style: KeyStyle) {
        self.style = style
        self.pressed = pressed
        while plates.count < layout.keys.count { addKey() }
        for index in plates.indices {
            let isUsed = index < layout.keys.count
            plates[index].isHidden = !isUsed
            guard isUsed else { continue }
            let frame = layout.keys[index].frame
            plates[index].frame = frame
            plates[index].cornerRadius = style.radius
            plates[index].backgroundColor = pressed.contains(index) ? style.pressed : style.key
            place(faces[index], style.picture(of: wanted[index]), in: CGRect(origin: .zero, size: frame.size))
        }
    }

    func setPressed(_ now: Set<Int>) {
        guard let style, now != pressed else { return }
        for index in pressed.symmetricDifference(now) where plates.indices.contains(index) {
            plates[index].backgroundColor = now.contains(index) ? style.pressed : style.key
        }
        pressed = now
    }

    /// While space moves the cursor the keys are blank, as on Apple’s keyboard.
    func setFaded(_ isFaded: Bool) {
        CATransaction.begin()
        CATransaction.setAnimationDuration(Tokens.Seconds.change)
        for face in faces { face.opacity = isFaded ? 0 : 1 }
        CATransaction.commit()
    }

    private func addKey() {
        let plate = CALayer(), face = CALayer()
        plate.cornerCurve = .continuous
        plate.addSublayer(face)
        layer.addSublayer(plate)
        plates.append(plate)
        faces.append(face)
    }
}

/// Puts a picture in the middle of a rectangle, on whole pixels so it stays sharp.
func place(_ face: CALayer, _ picture: KeyStyle.Picture?, in area: CGRect) {
    guard let picture else {
        face.contents = nil
        return
    }
    let scale = picture.scale
    func snap(_ value: CGFloat) -> CGFloat { (value * scale).rounded() / scale }
    face.contents = picture.image
    face.contentsScale = scale
    face.frame = CGRect(x: snap(area.midX - picture.size.width / 2), y: snap(area.midY - picture.size.height / 2),
                        width: picture.size.width, height: picture.size.height)
}
