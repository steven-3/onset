import UIKit

/// The violet line behind a swiping finger, faint at its tail.
final class SwipeTrail: UIView {
    var color = UIColor.clear

    private static let width: CGFloat = 7
    private static let head: CGFloat = 9
    /// The tail fades over this much of the way.
    private static let length: CGFloat = 420

    private var points: [CGPoint] = []
    private var isVanishing = false

    override init(frame: CGRect) {
        super.init(frame: frame)
        points.reserveCapacity(2048)
        isOpaque = false
        isUserInteractionEnabled = false
        isHidden = true
        // Two pixels a point are enough for a soft line, and half the memory of three.
        contentScaleFactor = 2
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("made in code only") }

    func show(_ path: [SwipePoint], in layout: KeyLayout) {
        if isHidden || isVanishing || path.count < points.count {
            layer.removeAllAnimations()
            isVanishing = false
            points.removeAll(keepingCapacity: true)
            alpha = 1
            isHidden = false
        }
        guard path.count > points.count else { return }
        for index in points.count..<path.count {
            points.append(layout.viewPoint(CGPoint(x: path[index].x, y: path[index].y)))
        }
        setNeedsDisplay()
    }

    /// Gone 180 ms after the finger. Its picture goes too: it is more than a megabyte.
    func vanish() {
        isVanishing = true
        UIView.animate(withDuration: 0.18, delay: 0, options: .curveEaseOut) {
            self.alpha = 0
        } completion: { _ in
            guard self.isVanishing else { return }
            self.isVanishing = false
            self.isHidden = true
            self.layer.contents = nil
            self.points.removeAll(keepingCapacity: true)
        }
    }

    override func draw(_ rect: CGRect) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        guard points.count > 1, let last = points.last else { return }
        // Each piece replaces what lies under it, so overlaps and joints do not add up.
        context.setBlendMode(.copy)
        context.setLineWidth(Self.width)
        context.setLineCap(.round)
        var way: CGFloat = 0
        for index in points.indices.dropFirst() { way += distance(points[index - 1], points[index]) }
        let fade = min(way, Self.length)
        for index in points.indices.dropFirst() {
            let share = fade > 0 ? 1 - min(1, way / fade) : 1
            context.setStrokeColor(color.cgColor.copy(alpha: 0.15 + 0.85 * share) ?? color.cgColor)
            // Through the middles, so sixty points a second look like one curve.
            let start = index == 1 ? points[0] : middle(points[index - 2], points[index - 1])
            let end = index == points.count - 1 ? points[index] : middle(points[index - 1], points[index])
            context.move(to: start)
            context.addQuadCurve(to: end, control: points[index - 1])
            context.strokePath()
            way -= distance(points[index - 1], points[index])
        }
        context.setFillColor(color.cgColor)
        context.fillEllipse(in: CGRect(x: last.x - Self.head, y: last.y - Self.head, width: 2 * Self.head, height: 2 * Self.head))
    }

    private func distance(_ a: CGPoint, _ b: CGPoint) -> CGFloat { hypot(a.x - b.x, a.y - b.y) }
    private func middle(_ a: CGPoint, _ b: CGPoint) -> CGPoint { CGPoint(x: (a.x + b.x) / 2, y: (a.y + b.y) / 2) }
}
