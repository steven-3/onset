import AppKit
import InflectCore

/// The same cutout draws against the dark card and as a macOS menu bar template.
enum Buddy: CaseIterable {
    case idle, listening, thinking, answering, done, failed, waiting

    init(_ alert: HelperAlert) {
        switch alert.mark {
        case .asking: self = .thinking
        case .answer: self = alert.button.isEmpty ? .answering : .done
        case .finished, .shot, .off: self = .done
        case .failed: self = .failed
        case .reminder:
            if case .unmake = alert.step { self = .done } else { self = .waiting }
        case .list: self = .answering
        case .event, .evening, .flight, .waiting, .hint: self = .waiting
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
        let level = self == .listening ? voice : 0
        round(0, 0, 0.8, 0.68, 0.26)
        round(0, -0.025, 0.63, 0.4, 0.18)
        for side: CGFloat in [-1, 1] {
            round(side * 0.46, -0.015, 0.08, 0.22 + level * 0.22, 0.04)
        }
        context.setFillColor(ink.cgColor)
        context.addPath(path)
        context.fillPath(using: .evenOdd)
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
            default:
                let (dx, y, height): (CGFloat, CGFloat, CGFloat) = switch self {
                case .listening: (0, -0.02 + level * 0.025, 0.11 + level * 0.09)
                case .thinking: (0.055, 0.055, 0.035)
                case .answering: (0.05, -0.045, 0.105)
                case .waiting: (0, 0, side < 0 ? 0.055 : 0.16)
                default: (0, -0.025, 0.085)
                }
                context.move(to: CGPoint(x: x + dx, y: y - height / 2))
                context.addLine(to: CGPoint(x: x + dx, y: y + height / 2))
            }
        }
        context.strokePath()
    }
}
