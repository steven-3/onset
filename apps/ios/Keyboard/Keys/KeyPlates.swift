import UIKit

/// The keys: a plate and a face for each, as plain layers.
final class KeyPlates {
    let layer = CALayer()

    private var plates: [CALayer] = []
    private var faces: [CALayer] = []
    private var wanted: [KeyFace] = []
    private var pressed: Set<Int> = []
    private var style: KeyStyle?

    func show(_ layout: KeyLayout, faces: [KeyFace], pressed: Set<Int>, style: KeyStyle) {
        self.style = style
        self.pressed = pressed
        wanted = faces
        while plates.count < layout.keys.count { addKey() }
        for index in plates.indices {
            let isUsed = index < layout.keys.count
            plates[index].isHidden = !isUsed
            guard isUsed else { continue }
            plates[index].frame = layout.keys[index].frame
            paint(index, style)
        }
    }

    func setPressed(_ now: Set<Int>) {
        guard let style, now != pressed else { return }
        let changed = pressed.symmetricDifference(now)
        pressed = now
        for index in changed where wanted.indices.contains(index) { paint(index, style) }
    }

    private func paint(_ index: Int, _ style: KeyStyle) {
        let isPressed = pressed.contains(index), plate = plates[index]
        let face = isPressed ? wanted[index].pressed : wanted[index]
        plate.backgroundColor = style.fill(face.plate, isPressed: isPressed)
        faces[index].show(face, in: plate.bounds, style: style)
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
        plate.cornerRadius = Tokens.Size.keyRadius
        plate.cornerCurve = .continuous
        plate.addSublayer(face)
        layer.addSublayer(plate)
        plates.append(plate)
        faces.append(face)
    }
}

extension CALayer {
    /// Puts the picture of a face where it belongs in a key.
    func show(_ face: KeyFace, in key: CGRect, style: KeyStyle) {
        let picture = style.picture(of: face, in: key.size)
        contents = picture?.image
        contentsScale = style.scale
        if let picture { frame = picture.frame.offsetBy(dx: key.minX, dy: key.minY) }
    }
}
