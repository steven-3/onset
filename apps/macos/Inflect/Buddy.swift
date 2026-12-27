import AppKit
import InflectCore

/// The same cutout draws against the dark card and as a macOS menu bar template.
enum Buddy: CaseIterable {
    case idle, listening, thinking, answering, done, failed, waiting

    struct Badge {
        let pose: Buddy
        let symbol: String
        let ink: NSColor

        static let thinking = Badge(pose: .thinking, symbol: "ellipsis.bubble.fill", ink: Ink.buddyAnswer)
        static let failed = Badge(pose: .failed, symbol: "exclamationmark.triangle.fill", ink: Ink.barWarning)

        static func forAlert(_ alert: HelperAlert) -> Badge {
            switch alert.mark {
            case .asking: return .thinking
            case .answer:
                return Badge(pose: alert.button.isEmpty ? .answering : .done, symbol: "text.bubble.fill", ink: Ink.buddyAnswer)
            case .waiting: return Badge(pose: .waiting, symbol: "questionmark.bubble.fill", ink: Ink.buddyWaiting)
            case .finished: return Badge(pose: .done, symbol: "checkmark.circle.fill", ink: Ink.barSuccess)
            case .failed:
                switch alert.step {
                case .open, .show: return Badge(pose: .failed, symbol: "xmark.circle.fill", ink: Ink.buddyFailure)
                default: return .failed
                }
            case .event: return Badge(pose: .waiting, symbol: "calendar", ink: Ink.buddyEvent)
            case .flight: return Badge(pose: .waiting, symbol: "airplane", ink: Ink.buddyFlight)
            case .evening: return Badge(pose: .waiting, symbol: "moon.stars.fill", ink: Ink.buddyEvening)
            case .reminder:
                if case .unmake = alert.step { return Badge(pose: .done, symbol: "checklist", ink: Ink.buddyAdded) }
                return Badge(pose: .waiting, symbol: "bell.fill", ink: Ink.buddyDue)
            case .off: return Badge(pose: .done, symbol: "bell.slash.fill", ink: Ink.barMuted)
            case .shot: return Badge(pose: .done, symbol: "camera.fill", ink: Ink.buddyShot)
            case .list: return Badge(pose: .answering, symbol: "calendar.badge.clock", ink: Ink.buddySchedule)
            case .hint: return Badge(pose: .waiting, symbol: "lightbulb.fill", ink: Ink.buddyHint)
            }
        }
    }

    static let width = DesignTokens.Bar.buddyWidth

    var image: NSImage {
        let width = DesignTokens.Bar.buddyMenuWidth
        let image = NSImage(size: CGSize(width: width, height: width), flipped: false) { rect in
            guard let context = NSGraphicsContext.current?.cgContext else { return false }
            draw(at: CGPoint(x: rect.midX, y: rect.midY), width: width, ink: .black, in: context)
            return true
        }
        image.isTemplate = true
        return image
    }

    func draw(at center: CGPoint, width: CGFloat, ink: NSColor, voice: CGFloat = 0, in context: CGContext) {
        context.saveGState()
        defer { context.restoreGState() }
        // Unit coordinates keep the visor and its eyes legible at both sizes.
        context.translateBy(x: center.x, y: center.y)
        context.scaleBy(x: width, y: width)
        let path = CGMutablePath()
        func round(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: CGFloat) {
            path.addRoundedRect(in: CGRect(x: x - w / 2, y: y - h / 2, width: w, height: h),
                                cornerWidth: r, cornerHeight: r)
        }
        let listening = self == .listening
        let pads: CGFloat = listening ? 0.34 + voice * 0.18 : 0.2
        round(0, 0, 0.8, 0.68, 0.26)
        round(0, -0.025, 0.63, 0.4, 0.18)
        for side: CGFloat in [-1, 1] {
            round(side * 0.46, -0.015, 0.08, pads, 0.04)
        }
        context.setFillColor(ink.cgColor)
        context.addPath(path)
        context.fillPath(using: .evenOdd)
        func eye(_ x: CGFloat, _ y: CGFloat, _ height: CGFloat) {
            context.move(to: CGPoint(x: x, y: y - height / 2))
            context.addLine(to: CGPoint(x: x, y: y + height / 2))
        }
        context.setStrokeColor(ink.cgColor)
        context.setLineWidth(0.09)
        context.setLineCap(.round)
        for side: CGFloat in [-1, 1] {
            let x = side * 0.13
            switch self {
            case .done:
                context.move(to: CGPoint(x: x - 0.055, y: -0.045))
                context.addQuadCurve(to: CGPoint(x: x + 0.055, y: -0.045), control: CGPoint(x: x, y: 0.09))
            case .failed:
                context.move(to: CGPoint(x: x - side * 0.045, y: 0.005))
                context.addLine(to: CGPoint(x: x + side * 0.045, y: -0.055))
            case .idle: eye(x, -0.025, 0.05)
            case .listening: eye(x, -0.02 + voice * 0.025, 0.12 + voice * 0.08)
            case .thinking: eye(x + 0.055, 0.055, 0.035)
            case .answering: eye(x + 0.05, -0.045, 0.105)
            case .waiting: eye(x, side < 0 ? -0.04 : 0.015, side < 0 ? 0.035 : 0.175)
            }
        }
        context.strokePath()
    }
}
