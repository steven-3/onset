import UIKit

/// The line behind a swiping finger. See `TrailShape`.
final class SwipeTrail: UIView {
    var color = UIColor.clear { didSet { shape.fillColor = color.cgColor } }

    private var points: [SwipePoint] = []
    private var layout: KeyLayout?
    private var lifted: TimeInterval?
    private var link: CADisplayLink?

    override static var layerClass: AnyClass { CAShapeLayer.self }
    private var shape: CAShapeLayer { layer as! CAShapeLayer }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        isUserInteractionEnabled = false
        // The path is new in every frame; nothing moves from one to the next by itself.
        shape.actions = ["path": NSNull(), "fillColor": NSNull()]
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("made in code only") }

    func show(_ path: [SwipePoint], in layout: KeyLayout) {
        points = path
        lifted = nil
        self.layout = layout
        draw(at: ProcessInfo.processInfo.systemUptime)
        guard link == nil, shape.path != nil else { return }
        let link = CADisplayLink(target: self, selector: #selector(tick))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    /// The rest runs out by itself.
    func lift() { lifted = points.last?.time }

    override func willMove(toWindow window: UIWindow?) {
        super.willMove(toWindow: window)
        // The link holds on to this view.
        if window == nil { stop() }
    }

    @objc private func tick(_ link: CADisplayLink) { draw(at: link.targetTimestamp) }

    private func draw(at now: TimeInterval) {
        shape.path = layout.flatMap { layout in
            TrailShape.path(points, at: TrailShape.clock(now, lifted: lifted)) { layout.viewPoint(CGPoint(x: $0.x, y: $0.y)) }
        }
        // Gone after the lift, or while the finger rests. The next place it goes to starts it again.
        if shape.path == nil { stop() }
    }

    private func stop() {
        link?.invalidate()
        link = nil
        points = []
        shape.path = nil
    }
}
