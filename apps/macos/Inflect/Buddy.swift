import AppKit
import InflectCore

/// One silhouette for the black card and the menu bar template.
enum Buddy: CaseIterable {
    case idle, listening, thinking, answering, waiting, reminder, done, failed, sleeping

    struct Source {
        let name: String
        let icon: NSImage?
        let symbol: String

        /// The app of a connection, for its icon. An agent in a terminal borrows that of its maker's app.
        static func bundleId(_ id: String) -> String? {
            switch id {
            case "t3_code": "com.t3tools.t3code"
            case "claude_code": "com.anthropic.claudefordesktop"
            case "codex": "com.openai.codex"
            case "grok", "grok_bot": "ai.x.grok"
            case "calendar": "com.apple.iCal"
            case "reminders": "com.apple.reminders"
            default: nil
            }
        }

        /// While that app is not on this Mac. Plain symbols, and no mark of somebody else.
        static func symbol(_ id: String) -> String {
            switch id {
            case "t3_code": "terminal.fill"
            case "claude_code": "asterisk"
            case "codex": "chevron.left.forwardslash.chevron.right"
            case "grok": "sparkles"
            case "grok_bot": "bubble.left.fill"
            case "calendar": "calendar"
            case "reminders": "checklist"
            default: "link"
            }
        }

        private static func of(_ id: String, name: String) -> Source {
            // Use the installed app's icon, also when a Nightly build handles its links.
            let app = bundleId(id).flatMap { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) }
            return Source(name: name, icon: app.map { NSWorkspace.shared.icon(forFile: $0.path) },
                          symbol: symbol(id))
        }

        private static let t3Code = of("t3_code", name: SettingMeta.groupLabel("helper.waiting"))
        private static let claudeCode = of("claude_code", name: CoreCopy.connectionClaudeCode)
        private static let codex = of("codex", name: CoreCopy.connectionCodex)

        /// The connection that a thread or a session is of, by the id of its news.
        static func connection(of item: String) -> String {
            ["claude_code", "codex"].first { item.hasPrefix($0 + ":") } ?? "t3_code"
        }

        /// Whose card it is. None when it lists several.
        static func forAlert(_ alert: HelperAlert, threads: ThreadExtras? = nil) -> Source? {
            // An answer from the service is about threads too, and still its own words.
            if let rows = threads?.card?.rows, let first = rows.first, alert.mark != .answer, alert.mark != .asking {
                return rows.allSatisfy { $0.source == first.source } ? named(first.source) : nil
            }
            return alert.source.flatMap(named)
        }

        static func named(_ id: String) -> Source? {
            switch id {
            case "t3_code": .t3Code
            case "claude_code": .claudeCode
            case "codex": .codex
            default: nil
            }
        }
    }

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
            case .event: return Badge(pose: .reminder, symbol: "calendar", ink: Ink.buddyEvent)
            case .flight: return Badge(pose: .reminder, symbol: "airplane", ink: Ink.buddyFlight)
            case .evening: return Badge(pose: .sleeping, symbol: "moon.stars.fill", ink: Ink.buddyEvening)
            case .reminder:
                if case .unmake = alert.step { return Badge(pose: .done, symbol: "checklist", ink: Ink.buddyAdded) }
                return Badge(pose: .reminder, symbol: "bell.fill", ink: Ink.buddyDue)
            case .off: return Badge(pose: .done, symbol: "bell.slash.fill", ink: Ink.barMuted)
            case .shot: return Badge(pose: .done, symbol: "camera.fill", ink: Ink.buddyShot)
            case .list: return Badge(pose: .done, symbol: "calendar.badge.clock", ink: Ink.buddySchedule)
            case .hint: return Badge(pose: .waiting, symbol: "lightbulb.fill", ink: Ink.buddyHint)
            }
        }
    }

    static let width = DesignTokens.Bar.buddyWidth

    var working: Bool { self == .listening || self == .thinking || self == .answering }

    /// Unit coordinates, with y up. The two pairs of side lobes fold into the ball.
    struct Shape {
        var body: CGFloat = 1
        var height: CGFloat = 1
        var tip: CGFloat = 0
        var lift: CGFloat = 0
        var spread: CGFloat = 0
        var bars: CGFloat = 0
        var drops: CGFloat = 0
        var gaze: CGPoint = CGPoint(x: 0.102, y: 0.088)
        var eye: CGPoint = CGPoint(x: 0.038, y: 0.164)
        var bend: CGFloat = 0
        var tilt: CGFloat = 0
        var wink: CGFloat = 0
        var eyes: CGFloat = 1
        var beat: CGFloat = 0

        func toward(_ end: Shape, by t: CGFloat) -> Shape {
            func mix(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + t * (b - a) }
            func point(_ a: CGPoint, _ b: CGPoint) -> CGPoint { CGPoint(x: mix(a.x, b.x), y: mix(a.y, b.y)) }
            return Shape(body: mix(body, end.body), height: mix(height, end.height),
                         tip: mix(tip, end.tip), lift: mix(lift, end.lift),
                         spread: mix(spread, end.spread), bars: mix(bars, end.bars),
                         drops: mix(drops, end.drops), gaze: point(gaze, end.gaze),
                         eye: point(eye, end.eye), bend: mix(bend, end.bend),
                         tilt: mix(tilt, end.tilt), wink: mix(wink, end.wink),
                         eyes: mix(eyes, end.eyes), beat: mix(beat, end.beat))
        }

        /// A rounded dome and a circular base. Pull the handles towards the centre to form a tip.
        private func lobe(_ path: CGMutablePath, x: CGFloat, y: CGFloat, width: CGFloat, height: CGFloat, tip: CGFloat) {
            guard width > 0, height > 0 else { return }
            let r = width / 2, h = height / 2
            let joint = -h * 0.24 * tip
            let tangent = r * 0.5523
            func p(_ u: CGFloat, _ v: CGFloat) -> CGPoint { CGPoint(x: x + u, y: y + v) }
            path.move(to: p(0, -h))
            for side: CGFloat in [1, -1] {
                let edge = r * side, handle = tangent * side
                let base = p(handle, -h), corner = p(edge, joint - (joint + h) * 0.5523)
                let shoulder = p(edge, joint + h * (0.5523 - 0.04 * tip))
                let top = p(handle * (1 - 0.74 * tip), h)
                if side == 1 {
                    path.addCurve(to: p(edge, joint), control1: base, control2: corner)
                    path.addCurve(to: p(0, h), control1: shoulder, control2: top)
                } else {
                    path.addCurve(to: p(edge, joint), control1: top, control2: shoulder)
                    path.addCurve(to: p(0, -h), control1: corner, control2: base)
                }
            }
            path.closeSubpath()
        }

        func draw(at center: CGPoint, width: CGFloat, in context: CGContext, template: Bool = false) {
            context.saveGState()
            defer { context.restoreGState() }
            context.translateBy(x: center.x, y: center.y + lift * width)
            context.scaleBy(x: width, y: width)
            let path = CGMutablePath()
            lobe(path, x: 0, y: 0, width: body, height: height, tip: tip)
            for side: CGFloat in [-1, 1] {
                let w = 0.105 * bars + 0.25 * drops
                let h = (0.48 + side * 0.12 * beat) * bars + 0.31 * drops
                lobe(path, x: side * spread, y: 0.105 * side * beat * drops, width: w, height: h, tip: drops)
                lobe(path, x: side * spread * 1.49, y: 0, width: 0.09 * bars,
                     height: (0.24 - side * 0.08 * beat) * bars, tip: 0)
            }
            context.saveGState()
            context.addPath(path)
            context.clip()
            if !template, let image = Buddy.texture {
                context.interpolationQuality = .none
                context.draw(image, in: CGRect(x: -0.55, y: -0.55, width: 1.1, height: 1.1))
            } else {
                context.setFillColor((template ? NSColor.black : Ink.blood).cgColor)
                context.fill(path.boundingBox)
            }
            context.restoreGState()
            guard eyes > 0 else { return }
            if template { context.setBlendMode(.clear) }
            context.setStrokeColor(NSColor.white.cgColor)
            context.setLineCap(.round)
            context.setLineWidth(0.115 * min(1, eyes))
            for side: CGFloat in [-1, 1] {
                let x = gaze.x + side * 0.143 * min(1, body * 1.4)
                let y = gaze.y - side * gaze.x * 0.14
                let dx = (eye.x + side * tilt) / 2
                let dy = (eye.y + side * wink) / 2
                context.move(to: CGPoint(x: x - dx, y: y - dy))
                context.addQuadCurve(to: CGPoint(x: x + dx, y: y + dy), control: CGPoint(x: x, y: y + bend))
            }
            context.strokePath()
        }

        var image: NSImage {
            let width = DesignTokens.Bar.buddyMenuWidth
            let image = NSImage(size: CGSize(width: width, height: width), flipped: false) { rect in
                guard let context = NSGraphicsContext.current?.cgContext else { return false }
                draw(at: CGPoint(x: rect.midX, y: rect.midY), width: width, in: context, template: true)
                return true
            }
            image.isTemplate = true
            return image
        }
    }

    private static let texture: CGImage? = {
        let count = Int(DesignTokens.Bar.buddyGrid)
        let inks = [Ink.bloodDeep, Ink.blood, Ink.bloodBright].map(\.cgColor)
        return Dither.image(columns: count, rows: count, inks: inks) { column, row in
            let x = (Double(column) + 0.5) / Double(count) * 2.2 - 1.1
            let y = (Double(row) + 0.5) / Double(count) * 2.2 - 1.1
            let light = Dither.ball(x: x, y: y) ?? 0.5
            return (4 * light - 1) / 3
        }
    }()

    var image: NSImage { shape().image }

    func shape(phase: CGFloat = 0, voice: CGFloat = 0) -> Shape {
        let pulse = sin(phase * 2 * .pi)
        switch self {
        case .idle: return Shape()
        case .listening:
            return Shape(body: 0.49, height: 0.76 + 0.2 * voice, tip: 0.34,
                         spread: 0.30, bars: 0.72 + 0.28 * voice, gaze: .zero,
                         eye: CGPoint(x: 0.012, y: 0.13 + 0.09 * voice), eyes: 0.78, beat: pulse)
        case .thinking:
            return Shape(body: 0.31, height: 0.39, tip: 0.86, lift: 0.035 * cos(phase * 4 * .pi),
                         spread: 0.36, drops: 1, eyes: 0, beat: pulse)
        case .answering:
            return Shape(body: 0.91, height: 0.98, tip: 0.56, gaze: CGPoint(x: 0.086 * pulse, y: -0.078),
                         eye: CGPoint(x: 0.022 * pulse, y: 0.155))
        case .waiting:
            return Shape(body: 0.92, tip: 0.22, gaze: CGPoint(x: -0.055, y: 0.11),
                         eye: CGPoint(x: -0.05, y: 0.20), wink: 0.092)
        case .reminder:
            return Shape(body: 0.82, tip: 1, gaze: CGPoint(x: -0.048, y: -0.096), eye: CGPoint(x: -0.025, y: 0.14))
        case .done:
            return Shape(height: 0.92, gaze: CGPoint(x: 0.036, y: 0.028),
                         eye: CGPoint(x: 0.142, y: 0), bend: 0.17, eyes: 0.85)
        case .failed:
            return Shape(height: 0.86, gaze: CGPoint(x: 0, y: -0.056),
                         eye: CGPoint(x: 0, y: -0.10), tilt: 0.137, eyes: 0.9)
        case .sleeping:
            return Shape(height: 0.68, lift: -0.12, gaze: CGPoint(x: 0, y: -0.032),
                         eye: CGPoint(x: 0.14, y: 0), bend: -0.082, eyes: 0.72)
        }
    }

    /// Interruption starts at the shape actually on screen, even between audio samples.
    struct Turn {
        let from: Shape
        let to: Buddy
        let start: Double

        /// The shoulders must open far enough for the drop before it leaves the edge.
        static func arrival(_ pose: Buddy, at time: Double) -> Turn {
            Turn(from: Shape(body: 0.36, tip: 1, lift: 0.58, eyes: 0), to: pose,
                 start: time + DesignTokens.DurationSeconds.barMorph / 2)
        }

        func sample(at time: Double, voice: CGFloat = 0) -> Shape {
            let elapsed = max(0, time - start)
            let target = to.shape(phase: elapsed / DesignTokens.DurationSeconds.buddyPulse, voice: voice)
            let t = min(1, elapsed / DesignTokens.DurationSeconds.buddyTurn)
            guard t < 1 else { return target }
            let spring = 1 - exp(-6 * t) * (cos(7 * t) + 6.0 / 7 * sin(7 * t))
            return from.toward(target, by: spring)
        }
    }

    static func glance(_ t: CGFloat, left: Bool) -> Shape {
        let look = pow(sin(t * .pi), 2)
        let closed = max(0, 1 - abs(t - 0.59) * 10)
        var shape = Shape()
        shape.gaze.x -= look * (left ? 0.244 : -0.035)
        shape.gaze.y += look * (left ? -0.102 : 0.11)
        shape.eye = CGPoint(x: 0.38 * shape.gaze.x + closed * 0.08, y: shape.eye.y * (1 - closed))
        shape.eyes -= closed * 0.4
        return shape
    }

    /// The menu item uses a still template between glances. No timer or display link ticks then.
    final class Menu {
        private var glance: Task<Void, Never>?
        private var shown: Buddy?
        private let canGlance: () -> Bool
        #if BEHAVIOR
        private(set) var glances = 0
        #endif

        init(canGlance: @escaping () -> Bool = { HelperAgent.canGlance }) {
            self.canGlance = canGlance
        }

        static func permitsGlance(away: Bool, idle: UInt64, lowPower: Bool, reduced: Bool) -> Bool {
            !away && idle < UInt64(DesignTokens.DurationMs.buddyIdleLimit) && !lowPower && !reduced
        }

        func show(_ pose: Buddy?, on button: NSStatusBarButton?) {
            guard shown != pose, let button else { return }
            shown = pose
            glance?.cancel()
            guard let pose else { return }
            let still = pose.image
            button.image = still
            guard pose == .idle else { return }
            glance = Task { [weak self, weak button] in
                var left = true
                let delay = DesignTokens.DurationMs.buddyRestMin...DesignTokens.DurationMs.buddyRestMax
                // Seven frames keep each step within an eye stroke at 18 pt. Frame four is the blink.
                let steps: [CGFloat] = [1 / 7, 2 / 7, 3 / 7, 0.59, 5 / 7, 6 / 7, 1]
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(Int.random(in: delay)))
                    guard !Task.isCancelled, let self, let button else { return }
                    guard canGlance() else { continue }
                    for t in steps {
                        if t == 1 {
                            button.image = still
                            #if BEHAVIOR
                            glances += 1
                            #endif
                            break
                        }
                        button.image = Buddy.glance(t, left: left).image
                        try? await Task.sleep(for: .milliseconds(DesignTokens.DurationMs.buddyGlance / steps.count))
                        guard !Task.isCancelled else { return }
                        guard canGlance() else { button.image = still; break }
                    }
                    left.toggle()
                }
            }
        }
    }
}
