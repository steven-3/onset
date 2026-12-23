import InflectCore
import AppKit

// The window stays prewarmed at the available size. Only the ink inside it moves.
final class PillView: NSView {
    enum Action: Equatable { case stop, cancel, settings(PermissionKind), models, undo, copy, dismiss }
    struct Control: Equatable {
        let name: String
        let action: Action
        let frame: CGRect
    }

    /// One thing the bar shows, from left to right.
    enum Part {
        case dot, wave(Int), clock
        case text(String), mode(String), key(String), symbol(String)

        fileprivate func width(clock: String) -> CGFloat {
            switch self {
            case .dot: StripLayout.dot
            case .wave(let count): Waveform.width(count)
            case .clock: ceil(measure(clock, clockFont))
            case .text(let words): ceil(measure(words))
            case .mode(let name): min(StripLayout.recoveryWidth, ceil(measure(name, wordsFont)))
            case .key(let key): ceil(measure(key, buttonFont)) + 2 * Space.small
            case .symbol: StripLayout.symbol
            }
        }
        fileprivate var shrinks: Bool {
            switch self {
            case .text, .mode, .key: true
            default: false
            }
        }
    }

    /// Faces of one scene change in place. Between two scenes the bar fades.
    enum Scene: Equatable { case listening, words, message(PillState) }

    struct Face {
        let state: PillState
        let words: String
        let locked: Bool
        let clock: String
        let width: CGFloat
        let height: CGFloat
        let leading: CGFloat
        let trailing: CGFloat
        let visibleLines: [String]
        fileprivate let parts: [(part: Part, x: CGFloat, width: CGFloat)]
        private var wide = false
        private var cuts: [Int] = []
        var hover: Action?
        var press: Action?

        var scene: Scene {
            if !visibleLines.isEmpty { return .words }
            if case .listening = state { return .listening }
            return .message(state)
        }
        fileprivate var open: Bool { if case .listening = state { true } else { false } }
        /// Cancel takes the place of what is at the right end while the pointer is there.
        fileprivate var covered: Bool { !locked && (hover ?? press) == .cancel }

        init(state: PillState, words: String = "", clock: String = Readout.clock(0), limit: CGFloat = size.width,
             previous: Face? = nil) {
            self.state = state
            self.clock = clock
            if case .listening(.handsFree, _) = state { locked = true } else { locked = false }
            let button = Space.small + StripLayout.control
            let end = locked ? button + StripLayout.gap : StripLayout.inset
            leading = end + StripLayout.dot + StripLayout.gap
            trailing = StripLayout.gap + Waveform.width(Waveform.wordsCount) + end
            if previous?.state == state {
                hover = previous?.hover
                press = previous?.press
            }
            switch state {
            case .listening, .working:
                guard !words.isEmpty else { break }
                self.words = words
                parts = []
                let compact = min(limit, StripLayout.compact.width)
                let insets = leading + trailing
                // Choose the final breaks once per recognition burst. Keep room
                // already opened for this take if a correction gets shorter.
                wide = previous?.wide == true || words.utf8.count > block || ceil(measure(words, wordsFont)) + insets > compact
                width = wide ? limit : compact
                visibleLines = Self.wrap(words, width: width - insets, previous: previous, cuts: &cuts)
                let tall = visibleLines.count > 1 || previous?.height == size.height
                height = tall ? size.height : StripLayout.compact.height
                return
            default: break
            }
            self.words = ""
            visibleLines = []
            height = StripLayout.compact.height
            let shown: [Part] = switch state {
            case .hint(let key, _): Self.hint(key)
            case .listening(_, let mode): [.dot, .wave(Waveform.count), .clock, .mode(mode)]
            case .working(let stage): [.wave(Waveform.restCount), .text(stage)]
            case .inserted, .learned: [.symbol("checkmark"), .text(state.message)]
            case .notPasted(.secureField, _, _): [.symbol("lock"), .text(state.message)]
            case .notPasted: [.symbol("tray.and.arrow.down"), .text(state.message)]
            // The tooltip and VoiceOver have the rest of a longer message.
            case .permission, .noModel, .error:
                [.symbol("exclamationmark.circle"), .text(state.message.components(separatedBy: ". ").first ?? state.message)]
            }
            let right: CGFloat = switch state {
            case .listening: end
            case .learned, .permission, .noModel, .error, .notPasted: StripLayout.gap + Self.buttonWidth(state) + Space.small
            default: StripLayout.inset
            }
            (parts, width) = Self.place(shown, clock: clock, left: end, right: right, limit: limit)
        }

        private static func hint(_ key: String) -> [Part] {
            let words = shortcutHint(shortcut: key).components(separatedBy: key).map { $0.trimmingCharacters(in: .whitespaces) }
            return [.text(words.first ?? ""), .key(key), .text(words.last ?? "")]
        }

        /// The one text that can be long, a mode's name or a sentence, gets the room the others leave.
        private static func place(_ parts: [Part], clock: String, left: CGFloat, right: CGFloat,
                                  limit: CGFloat) -> ([(part: Part, x: CGFloat, width: CGFloat)], CGFloat) {
            var widths = parts.map { $0.width(clock: clock) }
            var gaps = parts.indices.map { index -> CGFloat in
                guard index > 0 else { return 0 }
                if case .key = parts[index] { return Space.small }
                if case .key = parts[index - 1] { return Space.small }
                return StripLayout.gap
            }
            var total: CGFloat { left + right + widths.reduce(0, +) + gaps.reduce(0, +) }
            if total > limit, let long = parts.indices.filter({ parts[$0].shrinks }).max(by: { widths[$0] < widths[$1] }) {
                widths[long] = max(0, widths[long] - (total - limit))
                if widths[long] < StripLayout.control { widths[long] = 0; gaps[long] = 0 }
            }
            var x = left
            let placed = parts.indices.map { index in
                x += gaps[index]
                defer { x += widths[index] }
                return (part: parts[index], x: x, width: widths[index])
            }
            // An even width keeps every edge on a whole point, in the middle of an even panel.
            return (placed, min(limit, 2 * ceil(total / 2)))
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
                let styled = NSAttributedString(string: piece as String, attributes: [.font: wordsFont])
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

        var label: String { state.message }

        private static func recovery(_ state: PillState) -> (name: String, action: Action) {
            switch state {
            case .permission(let kind): ("Open Settings", .settings(kind))
            case .noModel: ("Choose model", .models)
            case .learned: (CoreCopy.undo, .undo)
            case .notPasted: (CoreCopy.copy, .copy)
            default: ("Dismiss", .dismiss)
            }
        }

        private static func buttonWidth(_ state: PillState) -> CGFloat {
            let (name, action) = recovery(state)
            return action == .dismiss ? StripLayout.control : ceil(measure(name, buttonFont)) + 2 * StripLayout.gap
        }

        func controls(in rect: CGRect) -> [Control] {
            func button(_ name: String, _ action: Action, width: CGFloat = StripLayout.control, left: Bool = false) -> Control {
                let x = left ? rect.minX + Space.small : rect.maxX - Space.small - width
                let frame = CGRect(x: x, y: rect.midY - StripLayout.control / 2, width: width, height: StripLayout.control)
                return Control(name: name, action: action, frame: frame)
            }
            switch state {
            case .listening:
                let cancel = button("Cancel", .cancel, left: locked)
                return locked ? [cancel, button("Stop", .stop)] : [cancel]
            case .learned, .permission, .noModel, .error, .notPasted:
                let (name, action) = Self.recovery(state)
                return [button(name, action, width: Self.buttonWidth(state))]
            default: return []
            }
        }
    }

    struct Frame {
        var width: CGFloat
        var height: CGFloat
        var alpha: CGFloat
        var leading: CGFloat
        /// 1 while the microphone is open. At 0 the waveform lies still and the words are dim.
        var voice: CGFloat
        /// How much of Cancel and Stop shows on a listening bar.
        var controls: CGFloat
        var layers: [(face: Face, weight: CGFloat)]
        var lineOpacity: [CGFloat] = []

        /// The first frame of a bar, already there and almost at its size.
        static func opening(_ face: Face) -> Frame {
            var frame = settled(face)
            frame.width -= Space.section
            frame.alpha = 0.5
            return frame
        }

        static func settled(_ face: Face) -> Frame {
            Frame(width: face.width, height: face.height, alpha: 1, leading: face.leading, voice: face.open ? 1 : 0,
                  controls: face.locked || face.covered ? 1 : 0, layers: [(face, 1)])
        }

        func closed() -> Frame {
            var frame = self
            frame.width = max(width - Space.section, height)
            frame.alpha = 0
            return frame
        }

        func toward(_ target: Frame, fraction: CGFloat) -> Frame {
            if fraction <= 0 { return self }
            if fraction >= 1 { return target }
            let t = 1 - pow(1 - fraction, 3)
            func mix(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + (b - a) * t }
            var frame = Frame(width: mix(width, target.width), height: mix(height, target.height),
                              alpha: mix(alpha, target.alpha), leading: mix(leading, target.leading),
                              voice: mix(voice, target.voice), controls: mix(controls, target.controls), layers: [])
            guard let old = layers.last, let new = target.layers.last?.face else { return frame }
            func fading(_ parts: some Sequence<(face: Face, weight: CGFloat)>) -> [(face: Face, weight: CGFloat)] {
                parts.compactMap { $0.weight * (1 - 2 * t) > 0.01 ? ($0.face, $0.weight * (1 - 2 * t)) : nil }
            }
            // A partial replaces the incoming words in place. Continue any
            // interrupted fade and fade in only rows that weren't there yet.
            if old.face.scene == new.scene {
                frame.layers = fading(layers.dropLast()) + [(new, mix(old.weight, 1))]
                frame.lineOpacity = new.visibleLines.indices.map { index in
                    guard old.face.visibleLines.indices.contains(index) else { return t }
                    return lineOpacity.indices.contains(index) ? mix(lineOpacity[index], 1) : 1
                }
            } else {
                frame.layers = fading(layers) + [(new, max(0, (t - 0.35) / 0.65))]
            }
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
    private static let labelFont = NSFont.systemFont(ofSize: TypeSize.label, weight: DesignTokens.TypeWeight.AppKit.medium)
    private static let clockFont = NSFont.monospacedDigitSystemFont(ofSize: TypeSize.label, weight: DesignTokens.TypeWeight.AppKit.medium)
    private static let buttonFont = Type.key
    static let wordsFont = NSFont.systemFont(ofSize: TypeSize.label)
    static func measure(_ text: String, _ font: NSFont = labelFont) -> CGFloat {
        (text as NSString).size(withAttributes: [.font: font]).width
    }

    private var face: Face
    private(set) var displayed: Frame
    private var animation: Task<Void, Never>?
    private var levels: [Float]
    private var clock: String
    var state: PillState { face.state }
    var action: ((Action) -> Void)?
    var hasActions: Bool { !subviews.isEmpty }
    override var intrinsicContentSize: NSSize { Self.size }

    init(_ state: PillState, words: String = "", levels: [Float] = [], clock: String = Readout.clock(0), initial: Frame? = nil) {
        face = Face(state: state, words: words, clock: clock)
        displayed = initial ?? .settled(face)
        self.levels = levels
        self.clock = clock
        super.init(frame: NSRect(origin: .zero, size: Self.size))
        // The bar is dark in both themes, and so is what stands on it.
        appearance = NSAppearance(named: .darkAqua)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        configure()
    }

    required init?(coder: NSCoder) { nil }

    override func resizeSubviews(withOldSize oldSize: NSSize) {
        super.resizeSubviews(withOldSize: oldSize)
        guard window is FloatingPanel, window?.isVisible == true,
              oldSize.width != bounds.width, bounds.width > 0 else { return }
        displayed.width = min(displayed.width, bounds.width)
        change()
        reshape()
    }

    private func rect(width: CGFloat, height: CGFloat) -> CGRect {
        CGRect(x: bounds.midX - width / 2, y: bounds.maxY - height, width: width, height: height)
    }

    /// Lays the bar out again for the same state, with other words, a longer time or another width.
    private func change(words: String? = nil) {
        face = Face(state: face.state, words: words ?? face.words, clock: clock, limit: bounds.width, previous: face)
        configure()
        if animation == nil, displayed.width == face.width, displayed.height == face.height {
            displayed = .settled(face)
            needsDisplay = true
        } else {
            animate(to: .settled(face), duration: Self.morph)
        }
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

    func show(_ state: PillState, words: String, levels: [Float], clock: String, appearing: Bool) {
        self.levels = levels
        self.clock = clock
        face = Face(state: state, words: words, clock: clock, limit: bounds.width, previous: face)
        configure()
        if appearing {
            displayed = .opening(face)
            needsDisplay = true
        }
        animate(to: .settled(face), duration: Self.morph)
    }

    func hear(_ words: String) {
        guard !words.isEmpty, face.words != words else { return }
        change(words: words)
    }

    func update(_ levels: [Float], clock: String) {
        self.levels = levels
        self.clock = clock
        if clock.count != face.clock.count { change() }
        needsDisplay = true
    }

    func disappear(_ completion: @escaping () -> Void) {
        subviews = []
        face = Face(state: face.state)
        setAccessibilityValue(nil)
        animate(to: displayed.closed(), duration: Self.leave, completion: completion)
    }

    fileprivate func feedback(_ control: Control, over: Bool, pressed: Bool) {
        if over { face.hover = control.action }
        else if face.hover == control.action { face.hover = nil }
        face.press = pressed ? control.action : nil
        animate(to: .settled(face), duration: Self.feedback)
    }

    private func animate(to target: Frame, duration: Double, completion: (() -> Void)? = nil) {
        animation?.cancel()
        var start = displayed
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            // Nothing moves. What the bar shows still fades.
            (start.width, start.height, start.leading) = (target.width, target.height, target.leading)
        }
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
        // Smoothing makes light text on this dark bar a weight heavier than it is.
        context.setShouldSmoothFonts(false)
        let rect = rect(width: displayed.width, height: displayed.height)
        faded(displayed.alpha, context) {
            let edge = rect.insetBy(dx: Space.hairline / 2, dy: Space.hairline / 2)
            Ink.barSurface.setFill()
            Ink.barEdge.setStroke()
            let shape = NSBezierPath(roundedRect: edge, xRadius: edge.height / 2, yRadius: edge.height / 2)
            shape.lineWidth = Space.hairline
            shape.fill()
            shape.stroke()
            for (face, weight) in displayed.layers {
                faded(weight, context) { draw(face, in: rect, context: context) }
            }
        }
    }

    private func draw(_ face: Face, in rect: CGRect, context: CGContext) {
        let quiet = 1 - displayed.controls
        let (dot, ink) = (dimmed(Ink.barRecording), dimmed(Ink.barText))
        func circle(_ x: CGFloat) {
            dot.setFill()
            let side = StripLayout.dot
            NSBezierPath(ovalIn: CGRect(x: x, y: rect.midY - side / 2, width: side, height: side)).fill()
        }
        func wave(_ count: Int, _ x: CGFloat) {
            Waveform.draw(levels, count: count, voice: displayed.voice, at: CGPoint(x: x, y: rect.midY), color: ink, in: context)
        }

        if !face.visibleLines.isEmpty {
            circle(rect.minX + displayed.leading - StripLayout.gap - StripLayout.dot)
            transcript(face, in: rect, color: ink, context: context)
            faded(face.locked || !face.open ? 1 : quiet, context) {
                wave(Waveform.wordsCount, rect.maxX - face.trailing + StripLayout.gap)
            }
        }
        let origin = self.rect(width: face.width, height: face.height).minX
        for (part, offset, width) in face.parts where width > 0 {
            let x = origin + offset
            switch part {
            case .dot: circle(x)
            case .wave(let count): wave(count, x)
            case .clock: label(clock, x: x, width: width, font: Self.clockFont)
            case .text(let words): label(words, x: x, width: width)
            case .mode(let name):
                faded(face.locked ? 1 : quiet, context) {
                    label(name, x: x, width: width, font: Self.wordsFont, color: Ink.barMuted)
                }
            case .key(let key):
                Ink.barControl.setFill()
                NSBezierPath(roundedRect: CGRect(x: x, y: rect.midY - LayoutSize.keyHeight / 2, width: width, height: LayoutSize.keyHeight),
                             xRadius: Radius.badge, yRadius: Radius.badge).fill()
                label(key, x: x + Space.small, width: width - 2 * Space.small, font: Self.buttonFont)
            case .symbol(let name):
                Glyphs.draw(name, color: name == "checkmark" ? Ink.barSuccess : Ink.barWarning, at: CGPoint(x: x + width / 2, y: rect.midY))
            }
        }
        for control in face.controls(in: face.open ? rect : self.rect(width: face.width, height: face.height)) {
            faded(face.open ? displayed.controls : 1, context) {
                PillButton.paint(control, hovered: face.hover == control.action, pressed: face.press == control.action, context: context)
            }
        }
    }

    /// A colour of the open microphone, on its way to the quiet one as the bar settles.
    private func dimmed(_ color: NSColor) -> NSColor {
        guard displayed.voice < 1, let quiet = Ink.barMuted.usingColorSpace(.sRGB), let color = color.usingColorSpace(.sRGB)
        else { return color }
        return quiet.blended(withFraction: displayed.voice, of: color) ?? quiet
    }

    private func faded(_ opacity: CGFloat, _ context: CGContext, _ draw: () -> Void) {
        guard opacity > 0 else { return }
        guard opacity < 1 else { return draw() }
        context.saveGState()
        context.setAlpha(opacity)
        context.beginTransparencyLayer(auxiliaryInfo: nil)
        draw()
        context.endTransparencyLayer()
        context.restoreGState()
    }

    private func transcript(_ face: Face, in rect: CGRect, color: NSColor, context: CGContext) {
        let x = rect.minX + displayed.leading
        let width = rect.width - displayed.leading - face.trailing
        guard width > 0 else { return }
        context.saveGState()
        context.clip(to: CGRect(x: x, y: rect.minY, width: width, height: rect.height))
        let lines = face.visibleLines
        let growth = (rect.height - StripLayout.compact.height) / (Self.size.height - StripLayout.compact.height)
        for (index, line) in lines.enumerated() {
            let offset = lines.count == 1 ? 0 : (index == 0 ? max(0, growth) : -1) * Space.inset
            let opacity = displayed.lineOpacity.indices.contains(index) ? displayed.lineOpacity[index] : 1
            label(line, x: x, width: width, font: Self.wordsFont, color: color.withAlphaComponent(opacity), offset: offset, transcript: true)
        }
        context.restoreGState()
    }

    private func label(_ title: String, x: CGFloat, width: CGFloat, font: NSFont = PillView.labelFont,
                       color: NSColor = Ink.barText, offset: CGFloat = 0, transcript: Bool = false) {
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: title, attributes: attributes))
        let length = CTLineGetTypographicBounds(line, nil, nil, nil)
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        context.textMatrix = .identity
        var inset: CGFloat = 0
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

/// Symbols of the bar. The bar draws up to twenty times a second, so each is made once.
private enum Glyphs {
    private static var made: [String: NSImage] = [:]

    static func draw(_ name: String, color: NSColor, at center: CGPoint) {
        if made[name] == nil {
            let config = NSImage.SymbolConfiguration(pointSize: TypeSize.label, weight: .semibold)
                .applying(.init(paletteColors: [color]))
            made[name] = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(config)
        }
        guard let image = made[name] else { return }
        image.draw(at: CGPoint(x: center.x - image.size.width / 2, y: center.y - image.size.height / 2),
                   from: .zero, operation: .sourceOver, fraction: 1)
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

    /// Stop is the main button of the bar.
    static func paint(_ control: PillView.Control, hovered: Bool, pressed: Bool, context: CGContext) {
        let bounds = control.frame
        context.saveGState()
        if pressed && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            context.translateBy(x: bounds.midX, y: bounds.midY)
            context.scaleBy(x: Motion.pressed, y: Motion.pressed)
            context.translateBy(x: -bounds.midX, y: -bounds.midY)
        }
        let stop = control.action == .stop
        (stop ? (pressed ? Ink.actionPressed : hovered ? Ink.actionHover : Ink.action)
            : (hovered || pressed ? Ink.barControlHover : Ink.barControl)).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: bounds.height / 2, yRadius: bounds.height / 2).fill()
        switch control.action {
        case .stop:
            Ink.barSurface.setFill()
            let glyph = StripLayout.stopGlyph
            NSBezierPath(roundedRect: CGRect(x: bounds.midX - glyph / 2, y: bounds.midY - glyph / 2, width: glyph, height: glyph),
                         xRadius: StripLayout.stopGlyphRadius, yRadius: StripLayout.stopGlyphRadius).fill()
        case .cancel, .dismiss:
            Glyphs.draw("xmark", color: Ink.barText, at: CGPoint(x: bounds.midX, y: bounds.midY))
        case .settings, .models, .undo, .copy:
            let text = NSAttributedString(string: control.name, attributes: [.font: Type.key, .foregroundColor: Ink.barText])
            let size = text.size()
            text.draw(at: CGPoint(x: bounds.midX - size.width / 2, y: bounds.midY - size.height / 2))
        }
        context.restoreGState()
    }
}
