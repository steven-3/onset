import InflectCore
import AppKit

// The window stays prewarmed at the available size. Only the ink inside it moves.
final class PillView: NSView {
    enum Action: Equatable { case stop, cancel, settings(PermissionKind), models, dismiss }
    struct Control: Equatable {
        let name: String
        let action: Action
        let frame: CGRect
    }

    struct Face {
        let state: PillState
        let words: String
        let locked: Bool
        let width: CGFloat
        let height: CGFloat
        let leading: CGFloat
        let trailing: CGFloat
        let visibleLines: [String]
        private var wide = false
        private var cuts: [Int] = []
        var hover: Action?
        var press: Action?

        init(state: PillState, words: String = "", limit: CGFloat = size.width, previous: Face? = nil) {
            self.state = state
            if case .listening(.handsFree, _) = state { locked = true } else { locked = false }
            leading = locked ? 72 : Space.menu
            trailing = locked ? 84 : 52
            let compact = min(limit, StripLayout.compact.width)
            switch state {
            case .listening where words.isEmpty: width = locked ? 156 : StripLayout.compact.height
            case .working where words.isEmpty: width = 192
            case .inserted(let destination, let style): width = min(compact, ceil(measure(destination.title(style: style))) + 64)
            case .hint(let key, _):
                width = min(compact, max(248, ceil((key as NSString).size(withAttributes: [.font: Type.key]).width) + 152))
            case .listening, .working:
                self.words = words
                if previous?.state == state {
                    hover = previous?.hover
                    press = previous?.press
                }
                let insets = leading + trailing
                // Choose the final breaks once per recognition burst. Keep room
                // already opened for this take if a correction gets shorter.
                wide = previous?.wide == true || words.utf8.count > block || measure(words) + insets > compact
                width = wide ? limit : compact
                visibleLines = Self.wrap(words, width: width - insets, previous: previous, cuts: &cuts)
                let tall = visibleLines.count > 1 || previous?.height == size.height
                height = tall ? size.height : StripLayout.compact.height
                return
            default: width = compact
            }
            self.words = ""
            visibleLines = []
            height = StripLayout.compact.height
        }

        // Wrap one block with the next as lookahead. The first natural line
        // start past each mark lets later partials skip the settled prefix.
        private static func wrap(_ words: String, width: CGFloat, previous: Face?, cuts: inout [Int]) -> [String] {
            let text = words as NSString
            if let previous, !previous.cuts.isEmpty, previous.width - previous.leading - previous.trailing == width {
                cuts = previous.cuts
                let old = previous.words as NSString
                // Retain a cut only if the text through the following lines
                // still matches. A correction may withdraw a whole phrase.
                while let last = cuts.last {
                    let length = last + block / 2
                    if length <= old.length {
                        let range = old.rangeOfComposedCharacterSequences(for: NSRange(location: 0, length: length))
                        if range.length <= text.length,
                           text.compare(old.substring(with: range), options: .literal, range: range) == .orderedSame { break }
                    }
                    cuts.removeLast()
                }
            }
            var start = cuts.last ?? 0
            var lines: [String] = []
            while start < text.length {
                let mark = (start / block + 1) * block
                let end = min(text.length, mark + block)
                let piece = text.substring(with: NSRange(location: start, length: end - start)) as NSString
                let styled = NSAttributedString(string: piece as String, attributes: [.font: labelFont])
                let typesetter = CTTypesetterCreateWithAttributedString(styled)
                var offset = 0
                while offset < piece.length {
                    let count = CTTypesetterSuggestLineBreak(typesetter, offset, width)
                    guard count > 0 else { return Array(lines.suffix(2)) }
                    if end == text.length {
                        let line = piece.substring(with: NSRange(location: offset, length: count)).trimmingCharacters(in: .whitespaces)
                        if !line.isEmpty { lines.append(line) }
                    }
                    offset += count
                    if end < text.length && start + offset >= mark {
                        cuts.append(start + offset)
                        break
                    }
                }
                start += offset
            }
            return Array(lines.suffix(2))
        }

        var recovery: CGFloat { width - Space.small - StripLayout.recoveryWidth }

        func controls(in rect: CGRect) -> [Control] {
            let left = rect.minX + Space.small
            let right = rect.maxX - Space.small - StripLayout.control
            func button(_ name: String, _ action: Action, _ x: CGFloat, width: CGFloat = StripLayout.control) -> Control {
                let frame = CGRect(x: x, y: rect.midY - StripLayout.control / 2, width: width, height: StripLayout.control)
                return Control(name: name, action: action, frame: frame)
            }
            switch state {
            case .listening:
                let cancel = button("Cancel", .cancel, locked ? left : right)
                return locked ? [cancel, button("Stop", .stop, right)] : [cancel]
            case .permission(let kind):
                return [button("Open Settings", .settings(kind), rect.minX + recovery, width: StripLayout.recoveryWidth)]
            case .noModel:
                return [button("Choose model", .models, rect.minX + recovery, width: StripLayout.recoveryWidth)]
            case .error, .saved: return [button("Dismiss", .dismiss, right)]
            default: return []
            }
        }

        var label: String {
            switch state {
            case let .hint(key, mode): "\(shortcutHint(shortcut: key)), \(mode)"
            case let .listening(_, mode): (locked ? "Listening hands-free, " : "Listening, ") + mode
            case .working(let stage): stage
            case .inserted(let destination, let style): destination.title(style: style)
            case .saved(.deliveryFailed): "Not pasted · Saved in History"
            case .saved(.secureField): "Password field · Saved in History"
            case .permission(let kind): "\(kind.rawValue) is off"
            case .noModel: CoreCopy.statusNoSpeechModel
            case .error(let error): error
            }
        }
    }

    struct Frame {
        var width: CGFloat
        var height: CGFloat
        var alpha: CGFloat
        var layers: [(face: Face, weight: CGFloat)]
        var lineOpacity: [CGFloat] = []
        var locking = false

        static let seed = Frame(width: 16, height: 14, alpha: 0.84, layers: [])
        static let hidden = Frame(width: 16, height: 14, alpha: 0, layers: [])

        static func settled(_ face: Face) -> Frame {
            Frame(width: face.width, height: face.height, alpha: 1, layers: [(face, 1)])
        }

        func toward(_ target: Frame, fraction: CGFloat) -> Frame {
            if fraction <= 0 { return self }
            if fraction >= 1 { return target }
            let t = 1 - pow(1 - fraction, 3)
            func mix(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + (b - a) * t }
            var frame = Frame(width: mix(width, target.width), height: mix(height, target.height),
                              alpha: mix(alpha, target.alpha), layers: target.layers)
            // Crossfade the controls, keeping one transcript even after the outgoing controls disappear.
            if let new = target.layers.last?.face, new.locked, !new.visibleLines.isEmpty {
                frame.locking = locking
                if let old = layers.last?.face, case .listening(.hold, _) = old.state {
                    frame.locking = !old.visibleLines.isEmpty
                }
            }
            // A partial replaces the incoming words in place. Continue any
            // interrupted fade and fade in only rows that weren't there yet.
            if let old = layers.last, let new = target.layers.first?.face,
               old.face.state == new.state, old.face.hover == new.hover, old.face.press == new.press {
                frame.layers = layers.dropLast().compactMap { face, weight in
                    let remaining = weight * (1 - 2 * t)
                    return remaining > 0.01 ? (face, remaining) : nil
                }
                frame.layers.append((new, mix(old.weight, 1)))
                frame.lineOpacity = new.visibleLines.indices.map { index in
                    guard old.face.visibleLines.indices.contains(index) else { return t }
                    return lineOpacity.indices.contains(index) ? mix(lineOpacity[index], 1) : 1
                }
                return frame
            }
            let replacement = layers.last?.face.state != target.layers.first?.face.state && !layers.isEmpty
            let outgoing = replacement ? max(0, 1 - t * 2) : 1 - t
            let incoming = replacement ? max(0, (t - 0.35) / 0.65) : t
            var parts = layers.compactMap { face, weight -> (Face, CGFloat)? in
                let remaining = weight * outgoing
                return remaining > 0.01 ? (face, remaining) : nil
            }
            for (face, weight) in target.layers {
                parts.append((face, weight * incoming))
            }
            frame.layers = parts
            return frame
        }
    }

    /// Characters laid out per partial update. Smaller keeps one update near 0.15 ms
    /// however long the take gets. Larger only costs time: the lines come out the same.
    static let block = 512
    static let morph = DesignTokens.DurationSeconds.barMorph
    static let feedback = DesignTokens.DurationSeconds.barFeedback
    static let leave = DesignTokens.DurationSeconds.barLeave
    private static let size = LayoutSize.strip
    private static let labelFont = NSFont.systemFont(ofSize: TypeSize.label, weight: .medium)
    private static let bodyFont = NSFont.systemFont(ofSize: TypeSize.control, weight: .medium)
    static func measure(_ text: String) -> CGFloat {
        (text as NSString).size(withAttributes: [.font: labelFont]).width
    }

    private var face: Face
    private(set) var displayed: Frame
    private var animation: Task<Void, Never>?
    private var levels: [Float]
    var state: PillState { face.state }
    var action: ((Action) -> Void)?
    var attachmentWidth: CGFloat = 0 {
        didSet { if oldValue != attachmentWidth { needsDisplay = true } }
    }
    var hasActions: Bool { !subviews.isEmpty }
    override var intrinsicContentSize: NSSize { Self.size }

    init(_ state: PillState, words: String = "", levels: [Float] = [], initial: Frame? = nil) {
        face = Face(state: state, words: words)
        displayed = initial ?? .settled(face)
        self.levels = levels
        super.init(frame: NSRect(origin: .zero, size: Self.size))
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        configure()
    }

    required init?(coder: NSCoder) { nil }

    override func resizeSubviews(withOldSize oldSize: NSSize) {
        super.resizeSubviews(withOldSize: oldSize)
        guard window is FloatingPanel, window?.isVisible == true,
              oldSize.width != bounds.width, bounds.width > 0 else { return }
        if case .listening = face.state, face.words.isEmpty {
            reshape()
            return
        }
        face = Face(state: face.state, words: face.words, limit: bounds.width, previous: face)
        configure()
        displayed.width = min(displayed.width, bounds.width)
        reshape()
        animate(to: .settled(face), duration: Self.morph)
    }

    private func rect(width: CGFloat, height: CGFloat) -> CGRect {
        CGRect(x: bounds.midX - width / 2, y: bounds.maxY - height, width: width, height: height)
    }

    private func configure() {
        setAccessibilityLabel(face.label)
        setAccessibilityValue(face.words.isEmpty ? nil : face.words)
        toolTip = face.label
        let controls = face.controls(in: rect(width: face.width, height: face.height))
        // Keep the views that own the current mouse press and tracking areas.
        // Their hit targets follow the animated shape in reshape().
        let current = subviews.compactMap { ($0 as? PillButton)?.control }
        if case .listening = face.state, current.map(\.action) == controls.map(\.action) { return }
        if current == controls { return }
        subviews = controls.map { control in
            PillButton(control) { [weak self] in self?.action?(control.action) }
        }
    }

    func show(_ state: PillState, words: String, levels: [Float], appearing: Bool) {
        face = Face(state: state, words: words, limit: bounds.width, previous: face)
        self.levels = levels
        configure()
        if appearing {
            displayed = .seed
            needsDisplay = true
        }
        animate(to: .settled(face), duration: Self.morph)
    }

    func hear(_ words: String) {
        guard !words.isEmpty, face.words != words else { return }
        face = Face(state: face.state, words: words, limit: bounds.width, previous: face)
        configure()
        if animation == nil, displayed.width == face.width, displayed.height == face.height {
            displayed = .settled(face)
            needsDisplay = true
            return
        }
        animate(to: .settled(face), duration: Self.morph)
    }

    func update(_ samples: [Float]) {
        levels = samples
        needsDisplay = true
    }

    func disappear(_ completion: @escaping () -> Void) {
        subviews = []
        face = Face(state: face.state)
        setAccessibilityValue(nil)
        animate(to: .hidden, duration: Self.leave, completion: completion)
    }

    fileprivate func feedback(_ control: Control, over: Bool, pressed: Bool) {
        if over { face.hover = control.action }
        else if face.hover == control.action { face.hover = nil }
        face.press = pressed ? control.action : nil
        animate(to: .settled(face), duration: Self.feedback)
    }

    private func animate(to target: Frame, duration: Double, completion: (() -> Void)? = nil) {
        animation?.cancel()
        animation = nil
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            displayed = target
            reshape()
            completion?()
            return
        }
        let start = displayed
        animation = Motion.play(for: duration) { [weak self] fraction in
            guard let self else { return }
            displayed = start.toward(target, fraction: fraction)
            reshape()
            if fraction == 1 {
                animation = nil
                completion?()
            }
        }
    }

    private func reshape() {
        if case .listening = face.state, !subviews.isEmpty {
            let moving = rect(width: displayed.width, height: displayed.height)
            for (button, control) in zip(subviews, face.controls(in: moving)) {
                if button.frame != control.frame { button.frame = control.frame }
            }
        }
        needsDisplay = true
        // The window shadow is cut from the drawn shape and is not recomputed on its own.
        window?.invalidateShadow()
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        if window?.isOpaque == false { context.clear(dirtyRect) }
        let rect = rect(width: displayed.width, height: displayed.height)
        let radius = min(rect.width, rect.height) / 2
        let shape = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)
        context.saveGState()
        context.setAlpha(displayed.alpha)
        // Continue the notch's lower edge into the badge. No pixels or hit
        // targets extend into the menu bar.
        let join = min(attachmentWidth, rect.width)
        if join > 0 {
            shape.append(NSBezierPath(rect: CGRect(x: rect.midX - join / 2, y: rect.midY,
                                                   width: join, height: rect.height / 2)))
        }
        shape.addClip()
        Ink.canvas.setFill()
        rect.fill()
        if rect.height < 30 {
            Ink.text.withAlphaComponent(min(1, (30 - rect.height) / 16)).setFill()
            NSBezierPath(ovalIn: CGRect(x: rect.midX - 2, y: rect.midY - 2, width: 4, height: 4)).fill()
        }
        if displayed.locking, let current = displayed.layers.last?.face {
            transcript(current, in: rect, color: Ink.text, context: context)
        }
        for (part, weight) in displayed.layers {
            context.saveGState()
            context.setAlpha(displayed.alpha * weight)
            context.beginTransparencyLayer(auxiliaryInfo: nil)
            draw(part, in: rect, context: context)
            context.endTransparencyLayer()
            context.restoreGState()
        }
        context.restoreGState()
    }

    private func draw(_ part: Face, in rect: CGRect, context: CGContext) {
        let target = self.rect(width: part.width, height: part.height)
        switch part.state {
        case let .hint(key, _):
            let width = max(LayoutSize.key, ceil((key as NSString).size(withAttributes: [.font: Type.key]).width) + Space.row)
            let rect = CGRect(x: round(bounds.midX - width / 2 - Space.tight), y: target.minY + Space.gap,
                              width: width, height: LayoutSize.keyHeight)
            Ink.inset.setFill()
            NSBezierPath(roundedRect: rect, xRadius: Radius.control, yRadius: Radius.control).fill()
            label("Hold", x: rect.minX - Space.setup, width: Space.setup)
            label(key, x: rect.minX, width: width, font: Type.key, center: true)
            label("to talk", x: rect.maxX + Space.small, width: Space.block)
        case .listening:
            if part.locked { symbol("lock.fill", x: rect.minX + Space.block) }
            if !displayed.locking { transcript(part, in: rect, color: Ink.text, context: context) }
            if part.locked || (part.hover == nil && part.press == nil) {
                let x = max(rect.midX, rect.maxX - (part.locked ? 64 : Space.section))
                let width = min(26, rect.width - 10)
                let height = min(24, rect.height - 10)
                let area = CGRect(x: x - width / 2, y: rect.midY - height / 2,
                                  width: width, height: height)
                Envelope.draw(levels.isEmpty ? [0, 0, 0, 0, 0] : levels.suffix(8).map { $0 },
                              in: area, context: context, color: Ink.text.cgColor)
            }
        case .working(let stage):
            if part.words.isEmpty { label(stage, x: target.minX, width: part.width, center: true) }
            else {
                transcript(part, in: rect, color: Ink.secondary, context: context)
                symbol("ellipsis", x: rect.maxX - 34)
            }
        case .inserted(let destination, _):
            let width = part.width - 64
            let x = round(target.midX - (width + Space.large) / 2)
            symbol(destination == .clipboard ? "doc.on.doc" : "checkmark", x: x)
            label(part.label, x: x + Space.large, width: width)
        case .permission, .noModel:
            symbol("exclamationmark.circle", x: target.minX + Space.menu)
            label(part.label, x: target.minX + StripLayout.label, width: part.recovery - StripLayout.label, font: Self.bodyFont)
        case .saved(let reason):
            symbol(reason == .secureField ? "lock" : "tray.and.arrow.down", x: target.minX + Space.menu)
            label(part.label, x: target.minX + StripLayout.label, width: part.width - 2 * StripLayout.label, font: Self.bodyFont)
        case .error(let error):
            symbol("exclamationmark.circle", x: target.minX + Space.menu)
            let summary = error.components(separatedBy: ". ").first ?? error
            label(summary, x: target.minX + StripLayout.label, width: part.width - 2 * StripLayout.label, font: Self.bodyFont)
        }
        let controls: [Control]
        if case .listening = part.state { controls = part.controls(in: rect) }
        else { controls = part.controls(in: target) }
        for control in controls {
            if case .listening = part.state, !part.locked, part.hover == nil && part.press == nil { continue }
            context.saveGState()
            context.translateBy(x: control.frame.minX, y: control.frame.minY)
            PillButton.paint(control, hovered: part.hover == control.action, isHighlighted: part.press == control.action)
            context.restoreGState()
        }
    }

    private func transcript(_ part: Face, in rect: CGRect, color: NSColor, context: CGContext) {
        let width = rect.width - part.leading - part.trailing
        guard !part.visibleLines.isEmpty, width > 0 else { return }
        let x = rect.minX + part.leading
        context.saveGState()
        context.clip(to: CGRect(x: x, y: rect.minY, width: width, height: rect.height))
        let lines = part.visibleLines
        for (index, line) in lines.enumerated() {
            let first = max(0, (rect.height - StripLayout.compact.height) / 2)
            let offset: CGFloat = lines.count == 1 ? 0 : (index == 0 ? first : -10)
            let opacity = displayed.lineOpacity.indices.contains(index) ? displayed.lineOpacity[index] : 1
            label(line, x: x, width: width, color: color.withAlphaComponent(opacity), offset: offset, transcript: true)
        }
        context.restoreGState()
    }

    private func symbol(_ name: String, x: CGFloat) {
        let config = NSImage.SymbolConfiguration(pointSize: TypeSize.label, weight: .medium)
            .applying(.init(paletteColors: [Ink.secondary]))
        guard let image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(config) else { return }
        image.draw(at: CGPoint(x: x + round((Space.menu - image.size.width) / 2),
                               y: round(bounds.maxY - (displayed.height + image.size.height) / 2)), from: .zero, operation: .sourceOver, fraction: 1)
    }

    private func label(_ title: String, x: CGFloat, width: CGFloat, font: NSFont = PillView.labelFont,
                       color: NSColor = Ink.text, center: Bool = false, offset: CGFloat = 0, transcript: Bool = false) {
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: title, attributes: attributes))
        let length = CTLineGetTypographicBounds(line, nil, nil, nil)
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        context.textMatrix = .identity
        var inset = center ? max(0, round((width - length) / 2)) : 0
        if transcript, CTLineGetOffsetForStringIndex(line, 0, nil) > CTLineGetOffsetForStringIndex(line, (title as NSString).length, nil) {
            inset = width - length
        }
        context.textPosition = CGPoint(x: x + inset,
                                       y: round(bounds.maxY - (displayed.height + font.ascender + font.descender) / 2 + offset))
        if length > width && !transcript {
            let token = CTLineCreateWithAttributedString(NSAttributedString(string: "…", attributes: attributes))
            if let clipped = CTLineCreateTruncatedLine(line, width, .end, token) { CTLineDraw(clipped, context) }
        } else { CTLineDraw(line, context) }
    }

}

// A button cell loads the standard AppKit bezel even when this bar draws every pixel itself.
private final class PillButton: NSView {
    let control: PillView.Control
    private let press: () -> Void
    private var hovered = false { didSet { if oldValue != hovered { update() } } }
    private var isHighlighted = false { didSet { if oldValue != isHighlighted { update() } } }
    private var hoverArea: NSTrackingArea?

    private func update() {
        (superview as? PillView)?.feedback(control, over: hovered, pressed: isHighlighted)
    }

    init(_ control: PillView.Control, press: @escaping () -> Void) {
        self.control = control
        self.press = press
        super.init(frame: control.frame)
        toolTip = control.name
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(control.name)
    }

    required init?(coder: NSCoder) { nil }

    override func accessibilityPerformPress() -> Bool {
        press()
        return true
    }

    override func mouseDown(with event: NSEvent) { isHighlighted = true }
    override func mouseDragged(with event: NSEvent) {
        isHighlighted = bounds.contains(convert(event.locationInWindow, from: nil))
    }
    override func mouseUp(with event: NSEvent) {
        isHighlighted = false
        if bounds.contains(convert(event.locationInWindow, from: nil)) { press() }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let hoverArea { removeTrackingArea(hoverArea) }
        let area = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                                  owner: self, userInfo: nil)
        addTrackingArea(area)
        hoverArea = area
    }
    override func mouseEntered(with event: NSEvent) { hovered = true }
    override func mouseExited(with event: NSEvent) { hovered = false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    static func paint(_ control: PillView.Control, hovered: Bool, isHighlighted: Bool) {
        let bounds = CGRect(origin: .zero, size: control.frame.size)
        let intent = control.action
        let title = control.name
        let fill: NSColor
        if intent == .stop {
            fill = isHighlighted ? Ink.actionPressed : hovered ? Ink.actionHover : Ink.action
        } else {
            fill = isHighlighted ? Ink.pressed : hovered ? Ink.hover : Ink.inset
        }
        fill.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: bounds.midY, yRadius: bounds.midY).fill()
        switch intent {
        case .stop:
            Ink.onAction.setFill()
            NSBezierPath(roundedRect: bounds.insetBy(dx: Space.inset, dy: Space.inset),
                         xRadius: Space.optical, yRadius: Space.optical).fill()
        case .cancel, .dismiss:
            Ink.secondary.setStroke()
            let cross = NSBezierPath()
            cross.lineWidth = 1.6
            cross.lineCapStyle = .round
            let box = bounds.insetBy(dx: 11, dy: 11)
            cross.move(to: box.origin)
            cross.line(to: CGPoint(x: box.maxX, y: box.maxY))
            cross.move(to: CGPoint(x: box.minX, y: box.maxY))
            cross.line(to: CGPoint(x: box.maxX, y: box.minY))
            cross.stroke()
        case .settings, .models:
            let attributes: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: TypeSize.control, weight: .medium), .foregroundColor: Ink.text
            ]
            let text = title as NSString
            let extent = text.size(withAttributes: attributes)
            text.draw(at: CGPoint(x: round(bounds.midX - extent.width / 2),
                                  y: round(bounds.midY - extent.height / 2)), withAttributes: attributes)
        }
    }
}
