import AppKit
import InflectCore

/// The map over the whole width, with a red drop for each place, and the places below it by their numbers.
struct MapParts: ShownParts {
    private typealias Bar = DesignTokens.Bar
    static let image = "map"
    private let map: FfiShownMap
    private let image: CGImage?
    private let frame: CGRect
    private let rows: [CGRect]
    /// One place alone stands in the title of the card.
    private let listed: Bool
    let bottom: CGFloat
    let spots: [ShowLayout.Spot]
    let spoken: String

    /// Of the picture of the map.
    static var size: CGSize { CGSize(width: AlertLayout.width - 2 * Bar.buddyInset, height: Bar.showMap) }

    init(_ map: FfiShownMap, images: [String: CGImage], box: CGRect) {
        (self.map, image, listed) = (map, images[Self.image], map.places.count > 1)
        // All of it stays in sight, with the marks of Apple. Around a wide notch the card is wider.
        let frame = CGRect(x: box.minX, y: box.minY, width: box.width, height: (Self.size.height * box.width / Self.size.width).rounded())
        self.frame = frame
        rows = listed ? map.places.indices.map { CGRect(x: box.minX - Space.unit, y: frame.maxY + Space.small + CGFloat($0) * Bar.showLine, width: box.width + 2 * Space.unit, height: Bar.showLine) } : []
        bottom = rows.last?.maxY ?? frame.maxY
        spots = [ShowLayout.Spot(frame: frame, action: .source(map.url), name: map.label)]
            + zip(map.places, rows).map { ShowLayout.Spot(frame: $1, action: .source($0.url), name: $0.label) }
        spoken = map.places.map { [$0.name, $0.address].filter { !$0.isEmpty }.joined(separator: ", ") }.joined(separator: ". ")
    }

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        let radius = Radius.card - Space.unit
        if let image { canvas.picture(image, in: frame, radius: radius, lit: lit == .source(map.url)) } else { canvas.fill(frame, Ink.barControl, radius: radius) }
        // The first is the best one, and its drop is on top.
        for (index, place) in map.places.enumerated().reversed() {
            let tip = CGPoint(x: frame.minX + CGFloat(place.x) * frame.width, y: frame.minY + CGFloat(place.y) * frame.height)
            guard frame.insetBy(dx: Space.unit, dy: Space.unit).contains(tip) else { continue }
            canvas.drop(at: tip, height: Bar.showDrop, lit: lit == .source(place.url))
            if listed { canvas.text("\(index + 1)", x: tip.x - Bar.showDrop / 2, width: Bar.showDrop, middle: tip.y - Bar.showDrop * 0.64, font: ShowType.mark, align: .center) }
        }
        let number = Bar.showToday
        for (index, (place, row)) in zip(map.places, rows).enumerated() {
            let left = frame.minX, start = left + number + Space.small
            canvas.text("\(index + 1)", x: left, width: number, middle: row.midY, font: ShowType.strong, color: Ink.bloodBright, align: .center)
            let name = min(ceil(PillView.measure(place.name, ShowType.line)) + 1, (frame.maxX - start) * 0.6)
            canvas.text(place.name, x: start, width: name, middle: row.midY)
            canvas.text(place.address, x: start + name + Space.gap, width: frame.maxX - start - name - Space.gap, middle: row.midY, color: Ink.barMuted)
        }
    }
}

extension ShowLayout.Canvas {
    /// A drop upside down with its tip at `tip`: Buddy marks the place.
    func drop(at tip: CGPoint, height: CGFloat, lit: Bool) {
        let at = CGPoint(x: card.minX + tip.x, y: card.maxY - tip.y), radius = height * 0.36
        let path = CGMutablePath()
        path.move(to: at)
        path.addCurve(to: CGPoint(x: at.x - radius, y: at.y + height - radius), control1: CGPoint(x: at.x - radius * 0.35, y: at.y + height * 0.22), control2: CGPoint(x: at.x - radius, y: at.y + height * 0.36))
        path.addArc(center: CGPoint(x: at.x, y: at.y + height - radius), radius: radius, startAngle: .pi, endAngle: 0, clockwise: true)
        path.addCurve(to: at, control1: CGPoint(x: at.x + radius, y: at.y + height * 0.36), control2: CGPoint(x: at.x + radius * 0.35, y: at.y + height * 0.22))
        path.closeSubpath()
        context.saveGState()
        context.setAlpha(reveal(tip.y))
        context.setShadow(offset: CGSize(width: 0, height: -1), blur: 3, color: NSColor.black.withAlphaComponent(0.5).cgColor)
        context.addPath(path)
        context.setFillColor((lit ? Ink.bloodBright : Ink.blood).cgColor)
        context.fillPath()
        context.restoreGState()
    }
}
