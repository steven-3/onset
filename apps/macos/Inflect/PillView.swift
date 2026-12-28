import InflectCore
import AppKit

// The window stays prewarmed at the available size. Only the ink inside it moves.
final class PillView: NSView {
    enum Action: Equatable {
        case stop, cancel, settings(PermissionKind), models, undo, copy, copyAnswer, dismiss
        /// Of an alert: its main button, bring it back later, its small menu, and no more of its kind.
        case step(FfiHelperStep), later, more, stopKind
    }
    struct Control: Equatable {
        let name: String
        let action: Action
        let frame: CGRect
        var main = false
    }

    /// One thing the bar shows, from left to right.
    enum Part {
        case wave(Int), text(String), key(String), symbol(String)

        fileprivate var width: CGFloat {
            switch self {
            case .wave(let count): Waveform.width(count)
            case .text(let words): ceil(measure(words))
            case .key(let key): ceil(measure(key, buttonFont)) + 2 * Space.small
            case .symbol: StripLayout.symbol
            }
        }
        fileprivate var shrinks: Bool {
            switch self {
            case .text, .key: true
            default: false
            }
        }
    }

    /// Faces of one scene change in place. Between two scenes the bar fades.
    enum Scene: Equatable { case take, buddy, message(PillState) }

    struct Face {
        let state: PillState
        let words: String
        let locked: Bool
        let width: CGFloat
        let height: CGFloat
        let leading: CGFloat
        let trailing: CGFloat
        let visibleLines: [String]
        /// The notch the bar wraps around. Then a message stands on lines below it.
        let notch: CGSize?
        let message: [String]
        private(set) var card: HelperAlert?
        private(set) var conversation = false
        fileprivate let symbol: String?
        fileprivate let parts: [(part: Part, x: CGFloat, width: CGFloat)]
        private var wide = false
        private var cuts: [Int] = []
        var hover: Action?
        var press: Action?

        var scene: Scene {
            if state.buddy != nil { return .buddy }
            return open || !visibleLines.isEmpty ? .take : .message(state)
        }
        fileprivate var open: Bool { if case .listening = state { true } else { false } }
        /// Cancel takes the place of what is at the right end while the pointer is there.
        fileprivate var covered: Bool { !locked && (hover ?? press) == .cancel }

        init(state: PillState, words: String = "", limit: CGFloat = size.width, notch: CGSize? = nil, previous: Face? = nil) {
            self.state = state
            self.notch = notch
            if case .listening(.handsFree, _) = state { locked = true } else { locked = false }
            if previous?.state == state {
                hover = previous?.hover
                press = previous?.press
            }
            if let buddy = state.buddy {
                parts = []
                symbol = nil
                if case .alert(let alert) = state { card = alert }
                width = min(limit, max(AlertLayout.width, notch.map(NotchLayout.width) ?? 0))
                let top = notch.map { $0.height + Space.unit } ?? AlertLayout.pad
                let inset = NotchLayout.inset
                leading = inset + (notch == nil ? Buddy.width + Space.gap : 0)
                conversation = card == nil || card?.mark == .asking || card?.mark == .answer
                if let card, !conversation {
                    self.words = ""
                    visibleLines = []
                    trailing = inset
                    message = Self.lines(card.line, most: 2, room: width - leading - trailing, font: Self.lineFont)
                    height = top + AlertLayout.content(message.count + card.rows.count, buttons: !card.button.isEmpty) + AlertLayout.pad
                    return
                }
                // Reserve Copy's place before the first word, so the question never rewraps when it arrives.
                trailing = inset + (notch == nil ? Self.copyWidth + Space.small : 0)
                if let card, card.mark == .answer { self.words = card.title }
                else { self.words = words }
                visibleLines = Self.wrap(self.words, width: width - leading - trailing, previous: previous, cuts: &cuts)
                let body: String
                if let card { body = card.mark == .answer ? card.line : card.headline }
                else { body = buddy == .listening ? CoreCopy.statusListeningEllipsis : state.message }
                message = Self.lines(body, most: Int.max, room: width - leading - inset, font: Self.answerFont)
                height = top + Self.questionHeight(visibleLines.count) + CGFloat(max(1, message.count)) * DesignTokens.TypeSize.lineEntry + AlertLayout.pad
                return
            }
            let shown = Self.shown(state)
            if let notch {
                leading = NotchLayout.inset
                trailing = NotchLayout.inset
                parts = []
                symbol = shown.lazy.compactMap { if case .symbol(let name) = $0 { name } else { nil } }.first
                let base = NotchLayout.width(notch)
                switch state {
                case .listening, .working:
                    if !words.isEmpty {
                        self.words = words
                        message = []
                        width = base
                        visibleLines = Self.wrap(words, width: base - 2 * NotchLayout.inset, previous: previous, cuts: &cuts)
                        // Keep a line already opened for this take if a correction gets shorter.
                        height = max(notch.height + NotchLayout.drop(visibleLines.count), previous.map { $0.words.isEmpty ? 0 : $0.height } ?? 0)
                        return
                    }
                default: break
                }
                self.words = ""
                visibleLines = []
                if case .listening = state {
                    message = []
                    width = base
                } else {
                    let button = Self.recovers(state) ? Self.buttonWidth(state) + StripLayout.gap : 0
                    let sentence = Self.sentence(state, shown), taken = button + 2 * NotchLayout.inset
                    let widths = [base, max(base, NotchLayout.wide), max(base, limit)]
                    (message, width) = Self.lines(sentence, beside: taken, widths: widths)
                }
                height = notch.height + NotchLayout.drop(message.count)
                return
            }
            symbol = nil
            message = []
            let wave = Waveform.width(Waveform.wordsCount)
            var end = StripLayout.inset
            if locked {
                end = Space.small + StripLayout.control + StripLayout.gap
            } else if case .listening = state, words.isEmpty {
                // Nothing said yet: a round badge with the waveform in its middle.
                end = (StripLayout.compact.height - wave) / 2
            }
            leading = end
            trailing = StripLayout.gap + wave + end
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
            if case .listening = state {
                parts = []
                width = 2 * ceil((2 * end + wave) / 2)
                return
            }
            let right = Self.recovers(state) ? StripLayout.gap + Self.buttonWidth(state) + Space.small : StripLayout.inset
            (parts, width) = Self.place(shown, left: end, right: right, limit: limit)
        }

        fileprivate static let lineFont = NSFont.systemFont(ofSize: TypeSize.control)

        fileprivate static let answerFont = NSFont.systemFont(ofSize: TypeSize.entry)
        private static let copyWidth = ceil(measure(CoreCopy.copy, buttonFont)) + 2 * Space.inset
        static func questionHeight(_ count: Int) -> CGFloat {
            count == 0 ? 0 : CGFloat(count) * AlertLayout.title + Space.unit
        }

        /// What happened stays whole behind a name that is too long.
        static func headline(_ alert: HelperAlert, room: CGFloat) -> String {
            guard !alert.what.isEmpty, measure(alert.headline) > room else { return alert.headline }
            var name = Substring(alert.title)
            while !name.isEmpty, measure("\(name)… \(alert.what)") > room { name = name.dropLast() }
            return name.trimmingCharacters(in: .whitespaces) + "… " + alert.what
        }

        private static func shown(_ state: PillState) -> [Part] {
            switch state {
            case .alert, .talking, .heard, .missed: []
            case let .hint(key, _, activation): hint(key, activation)
            case .listening: []
            case .working(let stage): [.wave(Waveform.wordsCount), .text(stage)]
            case .inserted, .learned: [.symbol("checkmark"), .text(state.message)]
            case .notPasted(.secureField, _, _): [.symbol("lock"), .text(state.message)]
            case .notPasted: [.symbol("tray.and.arrow.down"), .text(state.message)]
            // The tooltip and VoiceOver have the rest of a longer message.
            case .permission, .noModel, .error:
                [.symbol("exclamationmark.circle"), .text(state.message.components(separatedBy: ". ").first ?? state.message)]
            }
        }

        private static func recovers(_ state: PillState) -> Bool {
            switch state {
            case .learned, .permission, .noModel, .error, .notPasted: true
            default: false
            }
        }

        private static func sentence(_ state: PillState, _ shown: [Part]) -> String {
            if case let .hint(key, _, activation) = state { return shortcutHint(shortcut: key, activation: activation) }
            return shown.lazy.compactMap { if case .text(let words) = $0 { words } else { nil } }.first ?? ""
        }

        /// `text` on as many lines at most. The last ends in an ellipsis when it is drawn too long.
        private static func lines(_ text: String, most: Int, room: CGFloat, font: NSFont) -> [String] {
            let typesetter = CTTypesetterCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: font]))
            let whole = text as NSString
            var lines: [String] = [], start = 0
            while start < whole.length {
                let count = lines.count + 1 < most ? max(1, CTTypesetterSuggestLineBreak(typesetter, start, room)) : whole.length - start
                lines.append(whole.substring(with: NSRange(location: start, length: count)).trimmingCharacters(in: .whitespaces))
                start += count
            }
            return lines
        }

        /// A message on one line or two, in the narrowest bar that has room for it.
        private static func lines(_ text: String, beside taken: CGFloat, widths: [CGFloat]) -> ([String], CGFloat) {
            let typesetter = CTTypesetterCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: labelFont]))
            let whole = text as NSString
            for width in widths {
                let room = width - taken
                if measure(text) <= room { return ([text], width) }
                let first = CTTypesetterSuggestLineBreak(typesetter, 0, room)
                let rest = whole.substring(from: first)
                // At the widest the second line ends in an ellipsis.
                if measure(rest) <= room || width == widths.last {
                    return ([whole.substring(to: first).trimmingCharacters(in: .whitespaces), rest], width)
                }
            }
            return ([text], widths.last ?? 0)
        }

        private static func hint(_ key: String, _ activation: Activation) -> [Part] {
            let words = shortcutHint(shortcut: key, activation: activation).components(separatedBy: key).map { $0.trimmingCharacters(in: .whitespaces) }
            return [.text(words.first ?? ""), .key(key), .text(words.last ?? "")]
        }

        /// The one text that can be long gets the room the others leave.
        private static func place(_ parts: [Part], left: CGFloat, right: CGFloat, limit: CGFloat) -> ([(part: Part, x: CGFloat, width: CGFloat)], CGFloat) {
            var widths = parts.map(\.width)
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
        /// Where the title of an alert starts, from the top.
        fileprivate var top: CGFloat { notch.map { $0.height + Space.unit } ?? AlertLayout.pad }

        private static func recovery(_ state: PillState) -> (name: String, action: Action) {
            switch state {
            case .permission(let kind): ("Open Settings", .settings(kind))
            case .noModel: ("Choose model", .models)
            case .learned: (CoreCopy.undo, .undo)
            case .notPasted: (CoreCopy.copy, .copy)
            case .alert(let alert): (alert.button, .step(alert.step))
            default: ("Dismiss", .dismiss)
            }
        }

        private static func buttonWidth(_ state: PillState) -> CGFloat {
            let (name, action) = recovery(state)
            guard !name.isEmpty else { return 0 }
            return action == .dismiss ? StripLayout.control : ceil(measure(name, buttonFont)) + 2 * StripLayout.gap
        }

        func controls(in rect: CGRect) -> [Control] {
            if conversation {
                let copy = card?.mark == .answer && card?.button.isEmpty == false
                guard copy || state == .talking else { return [] }
                let side = notch == nil ? AlertLayout.button : NotchLayout.stop
                let width = copy ? Self.copyWidth : side
                let inset = notch.map { min(AlertLayout.pad, ((rect.width - $0.width) / 2 - width) / 2) } ?? NotchLayout.inset
                let x = rect.maxX - inset - width
                let y = rect.maxY - (notch.map { $0.height / 2 } ?? top + AlertLayout.title / 2) - side / 2
                let frame = CGRect(x: x, y: y, width: width, height: side)
                if copy { return [Control(name: CoreCopy.copy, action: .copyAnswer, frame: frame)] }
                return [Control(name: notch == nil ? "Cancel" : "Stop", action: notch == nil ? .cancel : .stop, frame: frame)]
            }
            if let card {
                guard !card.button.isEmpty else { return [] }
                var x = rect.minX + leading
                let y = rect.maxY - top - AlertLayout.content(message.count + card.rows.count)
                func button(_ name: String, _ action: Action) -> Control {
                    let width = ceil(measure(name, buttonFont)) + 2 * StripLayout.gap
                    defer { x += width + Space.small }
                    return Control(name: name, action: action, frame: CGRect(x: x, y: y, width: width, height: AlertLayout.button),
                                   main: action != .later)
                }
                let (name, action) = Self.recovery(state)
                let left = [button(name, action)] + (card.canWait ? [button(CoreCopy.helperLater, .later)] : [])
                guard card.canStop else { return left }
                let side = AlertLayout.button
                return left + [Control(name: CoreCopy.agendaMore, action: .more,
                                       frame: CGRect(x: rect.maxX - NotchLayout.inset - side, y: y, width: side, height: side))]
            }
            if let notch {
                if case .listening = state {
                    let side = NotchLayout.stop
                    return [Control(name: "Stop", action: .stop,
                                    frame: CGRect(x: rect.maxX - (NotchLayout.ear + side) / 2, y: rect.maxY - (notch.height + side) / 2,
                                                  width: side, height: side))]
                }
                guard Self.recovers(state) else { return [] }
                let (name, action) = Self.recovery(state)
                let size = CGSize(width: action == .dismiss ? NotchLayout.button : Self.buttonWidth(state), height: NotchLayout.button)
                let middle = rect.maxY - notch.height - Space.unit - CGFloat(message.count) * NotchLayout.row / 2
                return [Control(name: name, action: action,
                                frame: CGRect(x: rect.maxX - StripLayout.gap - size.width, y: middle - size.height / 2,
                                              width: size.width, height: size.height))]
            }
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
                guard Self.recovers(state) else { return [] }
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
        var trailing: CGFloat
        /// 1 while the microphone is open. At 0 the waveform lies still and the words are dim.
        var voice: CGFloat
        /// How much of Cancel and Stop shows on a listening bar.
        var controls: CGFloat
        var layers: [(face: Face, weight: CGFloat)]
        var lineOpacity: [CGFloat] = []

        /// The first frame of a bar, already there and almost at its size.
        static func opening(_ face: Face) -> Frame {
            var frame = settled(face)
            if let notch = face.notch {
                // It comes out of the notch.
                (frame.width, frame.height, frame.alpha) = (notch.width, notch.height, 0)
                return frame
            }
            frame.width = max(frame.width - Space.section, frame.height)
            frame.alpha = 0.5
            return frame
        }

        static func settled(_ face: Face) -> Frame {
            Frame(width: face.width, height: face.height, alpha: 1, leading: face.leading, trailing: face.trailing,
                  voice: face.open ? 1 : 0, controls: face.locked || face.covered || face.notch != nil ? 1 : 0, layers: [(face, 1)])
        }

        func closed() -> Frame {
            var frame = self
            if let notch = layers.last?.face.notch {
                (frame.width, frame.height, frame.alpha) = (notch.width, notch.height, 0)
                return frame
            }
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
                              alpha: mix(alpha, target.alpha),
                              leading: mix(leading, target.leading), trailing: mix(trailing, target.trailing),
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
    private static let buttonFont = Type.key
    static let wordsFont = NSFont.systemFont(ofSize: TypeSize.label)
    static func measure(_ text: String, _ font: NSFont = labelFont) -> CGFloat {
        (text as NSString).size(withAttributes: [.font: font]).width
    }

    private var face: Face
    private(set) var displayed: Frame
    private var animation: (task: Task<Void, Never>, target: Frame)?
    var onCardSettled: (() -> Void)?
    private var levels: [Float]
    var state: PillState { face.state }
    var action: ((Action) -> Void)?
    /// The pointer came onto an alert, or left it.
    var onHover: ((Bool) -> Void)?
    private var hoverArea: NSTrackingArea?
    var hasActions: Bool { !subviews.isEmpty }
    var notch: CGSize? { face.notch }
    override var intrinsicContentSize: NSSize {
        guard let notch else { return NSSize(width: Self.size.width, height: max(Self.size.height, face.height)) }
        return NSSize(width: face.width + 2 * NotchLayout.flare, height: max(notch.height + NotchLayout.drop(2), face.height))
    }
    /// The most a bar can take: around the notch the panel follows the bar, elsewhere the bar the panel.
    private var limit: CGFloat { notch == nil ? bounds.width : Self.size.width }

    init(_ state: PillState, words: String = "", levels: [Float] = [], initial: Frame? = nil) {
        face = Face(state: state, words: words, notch: initial?.layers.last?.face.notch)
        displayed = initial ?? .settled(face)
        self.levels = levels
        super.init(frame: .zero)
        setFrameSize(intrinsicContentSize)
        // The bar is dark in both themes, and so is what stands on it.
        appearance = NSAppearance(named: .darkAqua)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        configure()
    }

    required init?(coder: NSCoder) { nil }

    func button(for action: Action) -> NSView? {
        subviews.first { ($0 as? PillButton)?.control.action == action }
    }

    override func resizeSubviews(withOldSize oldSize: NSSize) {
        super.resizeSubviews(withOldSize: oldSize)
        guard window is FloatingPanel, window?.isVisible == true,
              oldSize != bounds.size, bounds.width > 0 else { return }
        displayed.height = min(displayed.height, bounds.height)
        displayed.width = min(displayed.width, bounds.width - (notch == nil ? 0 : 2 * NotchLayout.flare))
        if face.scene == .buddy, oldSize.width == bounds.width {
            // The text was already laid out. Only the buttons and tracking area moved.
            configure()
        } else {
            change()
        }
        reshape()
    }

    private func rect(width: CGFloat, height: CGFloat) -> CGRect {
        CGRect(x: bounds.midX - width / 2, y: bounds.maxY - height, width: width, height: height)
    }

    /// Lays the bar out again for the same state, with other words, a longer time or another width.
    private func change(words: String? = nil) {
        face = Face(state: face.state, words: words ?? face.words, limit: limit, notch: notch, previous: face)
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
        setAccessibilityValue(face.words.isEmpty || face.card?.mark == .answer ? nil : face.words)
        toolTip = face.label
        let controls = face.controls(in: rect(width: face.width, height: face.height))
        followPointer()
        // Keep the views that own the current mouse press and tracking areas.
        // Their hit targets follow the animated shape in reshape().
        let current = subviews.compactMap { ($0 as? PillButton)?.control }
        if case .listening = face.state, current.map(\.action) == controls.map(\.action) { return }
        if current == controls { return }
        subviews = controls.map { control in
            PillButton(control) { [weak self] in self?.action?(control.action) }
        }
    }

    /// Only an alert stays longer under the pointer.
    private func followPointer() {
        let frame = rect(width: face.width, height: face.height)
        if case .alert = face.state, hoverArea?.rect == frame { return }
        if let hoverArea { removeTrackingArea(hoverArea) }
        hoverArea = nil
        guard case .alert = face.state else { return }
        let area = NSTrackingArea(rect: frame, options: [.mouseEnteredAndExited, .activeAlways],
                                  owner: self, userInfo: nil)
        addTrackingArea(area)
        hoverArea = area
    }

    override func mouseEntered(with event: NSEvent) { if event.trackingArea === hoverArea { onHover?(true) } }
    override func mouseExited(with event: NSEvent) { if event.trackingArea === hoverArea { onHover?(false) } }

    /// Moves the bar between the notch and its place below the menu bar.
    func wrap(around notch: CGSize?) {
        guard notch != face.notch else { return }
        animation?.task.cancel()
        animation = nil
        face = Face(state: face.state, words: face.words, notch: notch)
        displayed = .settled(face)
        configure()
        reshape()
    }

    func show(_ state: PillState, words: String, levels: [Float], appearing: Bool) {
        self.levels = levels
        face = Face(state: state, words: words, limit: limit, notch: notch, previous: face)
        configure()
        if !appearing, face.scene == .buddy, displayed.layers.last?.face.scene == .buddy,
           displayed.width == face.width, displayed.height == face.height, animation == nil {
            displayed = .settled(face)
            needsDisplay = true
            return
        }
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

    func update(_ levels: [Float]) {
        self.levels = levels
        needsDisplay = true
    }

    func disappear(_ completion: @escaping () -> Void) {
        subviews = []
        face = Face(state: face.state, notch: notch)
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
        // A new word can arrive every 50 ms. Keep the current clock until the next line break.
        if let going = animation?.target, target.alpha == 1, going.alpha == 1,
           going.layers.last?.face.scene == .buddy, target.layers.last?.face.scene == .buddy,
           going.width == target.width, going.height == target.height {
            animation?.target = target
            return
        }
        animation?.task.cancel()
        var start = displayed
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            // Nothing moves. What the bar shows still fades.
            (start.width, start.height, start.leading, start.trailing) = (target.width, target.height, target.leading, target.trailing)
        }
        let task = Motion.play(for: duration) { [weak self] fraction in
            guard let self, let target = animation?.target else { return }
            displayed = start.toward(target, fraction: fraction)
            reshape()
            if fraction == 1 {
                animation = nil
                if target.alpha == 1, face.scene == .buddy { onCardSettled?() }
                completion?()
            }
        }
        animation = (task, target)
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
        if let notch {
            drawAround(notch, rect, context)
            return
        }
        faded(displayed.alpha, context) {
            let edge = rect.insetBy(dx: Space.hairline / 2, dy: Space.hairline / 2)
            Ink.barSurface.setFill()
            Ink.barEdge.setStroke()
            let buddy = displayed.layers.last?.face.scene == .buddy
            let radius = buddy ? DesignTokens.Bar.buddyRadius : min(edge.height, Self.size.height) / 2
            let shape = NSBezierPath(roundedRect: edge, xRadius: radius, yRadius: radius)
            shape.lineWidth = Space.hairline
            shape.fill()
            shape.stroke()
            if displayed.layers.contains(where: { $0.face.scene == .buddy }) { shape.addClip() }
            for (face, weight) in displayed.layers {
                faded(weight, context) { draw(face, in: rect, context: context) }
            }
        }
    }

    /// The shape stays black to the end, since it goes into the notch. Only what stands on it fades.
    private func drawAround(_ notch: CGSize, _ rect: CGRect, _ context: CGContext) {
        let still = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        faded(still ? displayed.alpha : 1, context) {
            let open = min(1, max(0, (rect.height - notch.height) / NotchLayout.drop(2)))
            let radius = NotchLayout.radius + (NotchLayout.radiusOpen - NotchLayout.radius) * open
            let flare = NotchLayout.flare
            let shape = CGMutablePath()
            shape.move(to: CGPoint(x: rect.minX - flare, y: rect.maxY))
            shape.addArc(tangent1End: CGPoint(x: rect.minX, y: rect.maxY), tangent2End: CGPoint(x: rect.minX, y: rect.minY), radius: flare)
            shape.addArc(tangent1End: CGPoint(x: rect.minX, y: rect.minY), tangent2End: CGPoint(x: rect.maxX, y: rect.minY), radius: radius)
            shape.addArc(tangent1End: CGPoint(x: rect.maxX, y: rect.minY), tangent2End: CGPoint(x: rect.maxX, y: rect.maxY), radius: radius)
            shape.addArc(tangent1End: CGPoint(x: rect.maxX, y: rect.maxY), tangent2End: CGPoint(x: rect.maxX + flare, y: rect.maxY), radius: flare)
            shape.closeSubpath()
            context.addPath(shape)
            context.setFillColor(Ink.barNotch.cgColor)
            context.fillPath()
            context.saveGState()
            context.addPath(shape)
            context.clip()
            faded(displayed.alpha, context) {
                for (face, weight) in displayed.layers {
                    faded(weight, context) { draw(face, around: notch, in: rect, context: context) }
                }
            }
            context.restoreGState()
        }
    }

    private func draw(_ face: Face, around notch: CGSize, in rect: CGRect, context: CGContext) {
        if face.scene == .buddy { return draw(card: face, context: context) }
        let ink = dimmed(Ink.barText)
        let ear = CGPoint(x: rect.minX + NotchLayout.ear / 2, y: rect.maxY - notch.height / 2)
        if let symbol = face.symbol {
            Glyphs.draw(symbol, color: Glyphs.ink(symbol), at: ear)
        } else {
            Waveform.draw(levels, count: Waveform.wordsCount, voice: displayed.voice,
                          at: CGPoint(x: ear.x - Waveform.width(Waveform.wordsCount) / 2, y: ear.y),
                          color: ink, most: NotchLayout.wave, in: context)
        }
        let controls = face.controls(in: rect)
        let take = face.scene == .take
        let right = !take && face.message.count > 0 ? controls.first.map { $0.frame.minX - StripLayout.gap } : nil
        let x = rect.minX + NotchLayout.inset
        let width = (right ?? rect.maxX - NotchLayout.inset) - x
        for (index, line) in (take ? face.visibleLines : face.message).enumerated() where width > 0 {
            let opacity = take && displayed.lineOpacity.indices.contains(index) ? displayed.lineOpacity[index] : 1
            label(line, x: x, width: width, font: take ? Self.wordsFont : Self.labelFont,
                  color: (take ? ink : Ink.barText).withAlphaComponent(opacity),
                  middle: rect.maxY - notch.height - Space.unit - (CGFloat(index) + 0.5) * NotchLayout.row, transcript: take)
        }
        for control in controls {
            PillButton.paint(control, hovered: face.hover == control.action, pressed: face.press == control.action, context: context)
        }
    }

    private func draw(card face: Face, context: CGContext) {
        guard let buddy = face.state.buddy else { return }
        // The panel grows downwards around the final text, with the face and controls pinned.
        let rect = self.rect(width: face.width, height: face.height)
        let top = rect.maxY - face.top
        let title = top - AlertLayout.title / 2
        let center = face.notch.map { CGPoint(x: rect.minX + NotchLayout.ear / 2, y: rect.maxY - $0.height / 2) }
            ?? CGPoint(x: rect.minX + NotchLayout.inset + Buddy.width / 2, y: title)
        let voice = buddy == .listening && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
            ? Waveform.strength(levels.last ?? 0) : 0
        let width = min(Buddy.width, face.notch?.height ?? Buddy.width)
        buddy.draw(at: center, width: width, ink: Ink.barText, voice: voice, in: context)
        if let badge = face.state.badge {
            let size = DesignTokens.Bar.buddyBadge
            let point = CGPoint(x: center.x + width / 2, y: center.y - width * 0.30)
            (face.notch == nil ? Ink.barSurface : Ink.barNotch).setFill()
            NSBezierPath(ovalIn: CGRect(x: point.x - size / 2, y: point.y - size / 2, width: size, height: size)).fill()
            Glyphs.draw(badge.symbol, color: badge.ink, at: point, fit: DesignTokens.Bar.buddySymbol)
        }
        let left = rect.minX + face.leading
        let end = rect.maxX - NotchLayout.inset
        if face.conversation {
            for (index, line) in face.visibleLines.enumerated() {
                label(line, x: left, width: rect.width - face.leading - face.trailing, font: Self.wordsFont,
                      color: Ink.barMuted, middle: title - CGFloat(index) * AlertLayout.title, transcript: true)
            }
            let start = top - Face.questionHeight(face.visibleLines.count)
            let row = DesignTokens.TypeSize.lineEntry
            for (index, line) in face.message.enumerated() {
                let y = start - (CGFloat(index) + 0.5) * row
                var x = left
                if buddy == .listening {
                    let dot = DesignTokens.Bar.dot
                    Ink.barRecording.setFill()
                    NSBezierPath(ovalIn: CGRect(x: left, y: y - dot / 2, width: dot, height: dot)).fill()
                    x += dot + Space.small
                }
                label(line, x: x, width: end - x, font: Face.answerFont, middle: y)
            }
        } else if let card = face.card {
            drawAlert(card, face: face, left: left, end: end, title: title)
        }
        for control in face.controls(in: rect) {
            PillButton.paint(control, hovered: face.hover == control.action, pressed: face.press == control.action, context: context)
        }
    }

    private func drawAlert(_ card: HelperAlert, face: Face, left: CGFloat, end: CGFloat, title: CGFloat) {
        label(Face.headline(card, room: end - left), x: left, width: end - left, middle: title)
        func middle(_ index: Int) -> CGFloat { title - AlertLayout.title / 2 - Space.optical - (CGFloat(index) + 0.5) * AlertLayout.row }
        for (index, line) in face.message.enumerated() {
            label(line, x: left, width: end - left, font: Face.lineFont, color: Ink.barMuted, middle: middle(index))
        }
        let whens = card.rows.map { ceil(Self.measure($0.when, Face.lineFont)) }.max() ?? 0
        for (index, row) in card.rows.enumerated() {
            let start = left + (whens > 0 ? whens + AlertLayout.whenGap : 0), middle = middle(face.message.count + index)
            label(row.when, x: left, width: whens, font: Face.lineFont, color: Ink.buddySchedule, middle: middle)
            label(row.title, x: start, width: end - start, font: Face.lineFont, color: row.when.isEmpty ? Ink.barMuted : Ink.barText, middle: middle)
        }
    }

    private func draw(_ face: Face, in rect: CGRect, context: CGContext) {
        if face.scene == .buddy { return draw(card: face, context: context) }
        let quiet = 1 - displayed.controls
        let ink = dimmed(Ink.barText)
        func wave(_ count: Int, _ x: CGFloat) {
            Waveform.draw(levels, count: count, voice: displayed.voice, at: CGPoint(x: x, y: rect.midY), color: ink, in: context)
        }

        if face.scene == .take {
            transcript(face, in: rect, color: ink, context: context)
            faded(face.locked || !face.open ? 1 : quiet, context) {
                wave(Waveform.wordsCount, rect.maxX - displayed.trailing + StripLayout.gap)
            }
        }
        let origin = self.rect(width: face.width, height: face.height).minX
        for (part, offset, width) in face.parts where width > 0 {
            let x = origin + offset
            switch part {
            case .wave(let count): wave(count, x)
            case .text(let words): label(words, x: x, width: width)
            case .key(let key):
                Ink.barControl.setFill()
                NSBezierPath(roundedRect: CGRect(x: x, y: rect.midY - LayoutSize.keyHeight / 2, width: width, height: LayoutSize.keyHeight),
                             xRadius: Radius.badge, yRadius: Radius.badge).fill()
                label(key, x: x + Space.small, width: width - 2 * Space.small, font: Self.buttonFont)
            case .symbol(let name):
                Glyphs.draw(name, color: Glyphs.ink(name), at: CGPoint(x: x + width / 2, y: rect.midY))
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
        let width = rect.width - displayed.leading - displayed.trailing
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
                       color: NSColor = Ink.barText, offset: CGFloat = 0, middle: CGFloat? = nil, transcript: Bool = false) {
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
                                       y: round((middle ?? bounds.maxY - displayed.height / 2) - (font.ascender + font.descender) / 2 + offset))
        if length > width && !transcript {
            let token = CTLineCreateWithAttributedString(NSAttributedString(string: "…", attributes: attributes))
            if let clipped = CTLineCreateTruncatedLine(line, width, .end, token) { CTLineDraw(clipped, context) }
        } else { CTLineDraw(line, context) }
    }
}

/// Symbols of the bar. The bar draws up to twenty times a second, so each is made once.
private enum Glyphs {
    private static var made: [String: NSImage] = [:]

    static func ink(_ name: String) -> NSColor {
        name == "checkmark" ? Ink.barSuccess : Ink.barWarning
    }

    static func draw(_ name: String, color: NSColor, at center: CGPoint, fit: CGFloat? = nil) {
        if made[name] == nil {
            let config = NSImage.SymbolConfiguration(pointSize: TypeSize.label, weight: .semibold)
                .applying(.init(paletteColors: [color]))
            made[name] = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(config)
        }
        guard let image = made[name] else { return }
        let scale = fit.map { $0 / max(image.size.width, image.size.height) } ?? 1
        let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
        image.draw(in: CGRect(x: center.x - size.width / 2, y: center.y - size.height / 2, width: size.width, height: size.height))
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

    /// Stop is the main button of the bar, and Open that of an alert with two.
    static func paint(_ control: PillView.Control, hovered: Bool, pressed: Bool, context: CGContext) {
        let bounds = control.frame
        context.saveGState()
        if pressed && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            context.translateBy(x: bounds.midX, y: bounds.midY)
            context.scaleBy(x: Motion.pressed, y: Motion.pressed)
            context.translateBy(x: -bounds.midX, y: -bounds.midY)
        }
        let stop = control.action == .stop
        let main = stop || control.main
        (main ? (pressed ? Ink.actionPressed : hovered ? Ink.actionHover : Ink.action)
            : (hovered || pressed ? Ink.barControlHover : Ink.barControl)).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: bounds.height / 2, yRadius: bounds.height / 2).fill()
        switch control.action {
        case .stop:
            Ink.barSurface.setFill()
            let glyph = bounds.height == NotchLayout.stop ? NotchLayout.stopGlyph : StripLayout.stopGlyph
            NSBezierPath(roundedRect: CGRect(x: bounds.midX - glyph / 2, y: bounds.midY - glyph / 2, width: glyph, height: glyph),
                         xRadius: StripLayout.stopGlyphRadius, yRadius: StripLayout.stopGlyphRadius).fill()
        case .cancel, .dismiss:
            Glyphs.draw("xmark", color: Ink.barText, at: CGPoint(x: bounds.midX, y: bounds.midY))
        case .more:
            Glyphs.draw("ellipsis", color: Ink.barText, at: CGPoint(x: bounds.midX, y: bounds.midY))
        case .settings, .models, .undo, .copy, .copyAnswer, .step, .later, .stopKind:
            let text = NSAttributedString(string: control.name, attributes: [.font: Type.key, .foregroundColor: main ? Ink.barSurface : Ink.barText])
            let size = text.size()
            text.draw(at: CGPoint(x: bounds.midX - size.width / 2, y: bounds.midY - size.height / 2))
        }
        context.restoreGState()
    }
}
