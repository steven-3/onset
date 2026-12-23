import CoreGraphics
import Foundation

/// The outline of the line behind a swiping finger: wide at the finger, and narrower the longer ago
/// the finger was there, until nothing is left. It shrinks by the clock, so it also runs out while
/// the finger rests and after it lifts. All as measured on Apple’s keyboard.
nonisolated enum TrailShape {
    static func width(age: TimeInterval) -> CGFloat {
        Tokens.Size.trail * CGFloat(max(0, 1 - max(0, age) / Tokens.Seconds.trail))
    }

    /// The time to draw for. Without a finger the clock of the line goes slower.
    static func clock(_ now: TimeInterval, lifted: TimeInterval?) -> TimeInterval {
        guard let lifted, now > lifted else { return now }
        return lifted + (now - lifted) * Tokens.Seconds.trail / Tokens.Seconds.trailLeave
    }

    /// Nil when every point is too old. `place` turns a point of the path into one of the view.
    static func path(_ points: [SwipePoint], at now: TimeInterval, place: (SwipePoint) -> CGPoint) -> CGPath? {
        let path = CGMutablePath()
        var next: (centre: CGPoint, radius: CGFloat)?
        for point in points.reversed() {
            let radius = width(age: now - point.time) / 2
            guard radius > 0 else { break }
            let centre = place(point)
            // Everything turns the same way round, so where pieces overlap they are one.
            path.addArc(center: centre, radius: radius, startAngle: 0, endAngle: 2 * .pi, clockwise: false)
            path.closeSubpath()
            if let next {
                let dx = next.centre.x - centre.x, dy = next.centre.y - centre.y, way = hypot(dx, dy)
                if way > 0 {
                    let side = CGVector(dx: -dy / way, dy: dx / way)
                    path.addLines(between: [
                        CGPoint(x: centre.x - side.dx * radius, y: centre.y - side.dy * radius),
                        CGPoint(x: next.centre.x - side.dx * next.radius, y: next.centre.y - side.dy * next.radius),
                        CGPoint(x: next.centre.x + side.dx * next.radius, y: next.centre.y + side.dy * next.radius),
                        CGPoint(x: centre.x + side.dx * radius, y: centre.y + side.dy * radius),
                    ])
                    path.closeSubpath()
                }
            }
            next = (centre, radius)
        }
        return path.isEmpty ? nil : path
    }
}
