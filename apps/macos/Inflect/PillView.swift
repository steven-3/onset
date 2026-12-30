import InflectCore
import AppKit

// The window stays prewarmed at the available size. Only the ink inside it moves.
final class PillView: NSView, NSTextFieldDelegate {
    enum Action: Equatable {
        case stop, cancel, settings(PermissionKind), models, undo, copy, copyAnswer, dismiss
        /// Of an alert: its main button, bring it back later, its small menu, and no more of its kind.
        case step(FfiHelperStep), later, more, stopKind, pin, send, openUpdate
        /// About a thread of T3 Code: for the engine, one of the answers to pick from, and Send on a draft.
        case thread(ThreadRequest), option(Int), sendDraft
        /// The address of a page that the answer cites.
        case source(String)
        /// The reminder that is meant, of several.
        case pickReminder(String)
        /// The file that is meant, of several. `shows`: in the Finder.
        case pickFile(UInt64, shows: Bool)
    }
    struct Control: Equatable {
        let name: String
        let action: Action
        let frame: CGRect
        var main = false
        var symbol: String?
        var selected = false
        /// A line of the card. It shows itself only under the pointer.
        var row = false
        /// What stands on it, where that is not its name.
        var title: String?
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

    /// A dictation into the field of the card, which stays and shows it in its header.
    enum Take: Equatable { case listening, working(String) }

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
        /// The titles of a list, each on one line or two.
        private(set) var titles: [[String]] = []
        private(set) var card: HelperAlert?
        private(set) var threads: ThreadExtras?
        private(set) var draft: DraftLayout?
        private(set) var show: ShowLayout?
        private(set) var source: Buddy.Source?
        private(set) var conversation = false
        private(set) var header: CGFloat = 0
        private(set) var answer: [NSAttributedString] = []
        var pinned = false
        var take: Take?
        /// The live chat is open: he listens, whatever else the card shows.
        private(set) var chat = false
        /// The field is there on every card.
        private var hasField = false
        /// The character listens and works for a dictation as it does for a question.
        fileprivate var pose: Buddy? {
            switch take {
            // He has nothing else to do.
            case nil where chat && (complete || card?.mark == .hint): .listening
            case nil: state.buddy
            case .listening: .listening
            case .working: .thinking
            }
        }
        var complete: Bool { card?.mark == .answer && card?.button.isEmpty == false }
        /// It has the field for a question: after an answer, and to ask again what the user typed and nobody answered.
        var asks: Bool { draft == nil && (hasField || complete || threads?.again.isEmpty == false) }
        /// It asks before a tool is used, and shows all that goes out.
        fileprivate var asksFirst: Bool { Self.asksFirst(card) }
        private static func asksFirst(_ card: HelperAlert?) -> Bool { if case .useTool = card?.step { true } else { false } }
        /// Puts a new text where the user's own is selected.
        fileprivate var replaces: Bool { Self.replaces(card) }
        private static func replaces(_ card: HelperAlert?) -> Bool {
            if let card, card.mark == .answer, case .replace = card.step { true } else { false }
        }
        /// The pages that a whole answer cites, below it.
        private var sources: [FfiSource] { complete ? threads?.sources ?? [] : [] }
        /// Where they stand, from the top of the card.
        fileprivate var sourcesTop: CGFloat = 0
        var compact: Bool { scene == .buddy && height == header }
        var top: CGFloat { header + Space.small }
        var field: CGRect {
            CGRect(x: DesignTokens.Bar.buddyInset, y: Space.gap,
                   width: width - 2 * DesignTokens.Bar.buddyInset, height: DesignTokens.Bar.buddyField)
        }
        fileprivate let symbol: String?
        fileprivate let parts: [(part: Part, x: CGFloat, width: CGFloat)]
        private var wide = false
        private var cuts: [Int] = []
        var hover: Action?
        var press: Action?
        /// Copy was pressed a moment ago, on a card that stays.
        var copied = false

        var scene: Scene {
            if state.buddy != nil { return .buddy }
            return open || !visibleLines.isEmpty ? .take : .message(state)
        }
        fileprivate var open: Bool { if case .listening = state { true } else { false } }
        /// Cancel takes the place of what is at the right end while the pointer is there.
        fileprivate var covered: Bool { !locked && (hover ?? press) == .cancel }

        init(state: PillState, words: String = "", limit: CGFloat = size.width, notch: CGSize? = nil, threads: ThreadExtras? = nil, draft text: String? = nil,
             chat: Bool = false, field: Bool = false, previous: Face? = nil) {
            self.state = state
            self.chat = chat
            hasField = chat || field
            self.notch = notch
            if case .listening(.handsFree, _) = state { locked = true } else { locked = false }
            if previous?.state == state {
                hover = previous?.hover
                press = previous?.press
                pinned = previous?.pinned == true
            }
            if let buddy = state.buddy {
                parts = []
                symbol = nil
                if case .alert(let alert) = state {
                    card = alert
                    source = Buddy.Source.forAlert(alert, threads: threads)
                }
                if case .update = state {
                    card = HelperAlert(mark: .hint, title: state.message, what: "", line: CoreCopy.updateRestarts, rows: [],
                                       button: CoreCopy.helperOpen, step: .nothing, canWait: false, canStop: false)
                }
                let metrics = DesignTokens.Bar.self
                let isWide = switch threads?.show {
                case .agenda(let agenda)?: WeekParts.isWide(agenda)
                case .board(let board)?: board.size == .large
                default: false
                }
                let least = isWide ? metrics.alertWide : AlertLayout.width
                width = min(limit, max(least, (notch?.width ?? 0) + 2 * metrics.buddyWing))
                conversation = card == nil || card?.mark == .asking || card?.mark == .answer
                let inset = metrics.buddyInset
                // Reserve the answer symbol's column from the first spoken word.
                leading = inset + metrics.buddySymbol + Space.gap
                trailing = inset
                let room = width - leading - trailing
                let compact = !chat && conversation && words.isEmpty && buddy.working && card?.mark != .answer
                header = max(notch?.height ?? 0, compact ? metrics.buddyCompactHeader : metrics.buddyHeader)
                let top = header + Space.small
                self.threads = threads
                if let card, !conversation {
                    self.words = ""
                    visibleLines = []
                    if let draft = threads?.card?.draft {
                        message = draft.about.flatMap { ShowType.lines($0, width: room, font: Self.lineFont, most: 3) }
                        let layout = DraftLayout(draft, text: text ?? draft.text, top: top, left: leading, room: room, about: message)
                        self.draft = layout
                        height = layout.height
                        return
                    }
                    message = ShowType.lines(card.line, width: room, font: Self.lineFont, most: Self.asksFirst(card) ? .max : 2)
                    if let show = threads?.show {
                        let layout = ShowLayout(show, images: threads?.images ?? [:], below: top + AlertLayout.content(message.count, buttons: false) + Space.inset, top: top, left: leading, width: width)
                        self.show = layout
                        height = layout.height + (hasField || threads?.again.isEmpty == false ? metrics.buddyField + Space.gap : 0)
                        return
                    }
                    // A thread has its place in one line, and is cut by itself.
                    let whens = card.rows.map { ceil(PillView.measure($0.when, Self.lineFont)) }.max() ?? 0
                    let beside = room - (whens > 0 ? whens + AlertLayout.whenGap : 0), most = Self.asksFirst(card) ? Int.max : threads?.card == nil ? 2 : 1
                    titles = card.rows.map { $0.title.isEmpty ? [""] : ShowType.lines($0.title, width: beside, font: Self.lineFont, most: most) }
                    let content = AlertLayout.content(message.count + titles.reduce(0) { $0 + $1.count }, buttons: !card.button.isEmpty || threads?.card?.allow != nil)
                    height = top + max(content, metrics.buddySymbol) + AlertLayout.pad
                        + (hasField || threads?.again.isEmpty == false ? metrics.buddyField + Space.gap : 0)
                    return
                }
                let reply = card.flatMap { $0.mark == .answer ? $0 : nil }
                self.words = reply?.title ?? words
                visibleLines = Self.wrap(self.words, width: room, previous: previous, cuts: &cuts)
                let body = reply?.line ?? (buddy == .failed ? state.message : "")
                answer = chat && buddy == .thinking ? [NSAttributedString(string: CoreCopy.askThinking, attributes: [.font: Self.answerFont, .foregroundColor: Ink.barMuted])]
                    // The new text of a rewrite looks as it will in the app.
                    : Self.answerLines(body, room: room, isPlain: Self.replaces(card))
                message = answer.map { $0.string.trimmingCharacters(in: .whitespaces) }
                let rows = Self.questionHeight(visibleLines.count) + CGFloat(answer.count) * DesignTokens.TypeSize.lineEntry
                // The rising dots have their own room below the text. Trade that space for
                // the field when the last line arrives, keeping the question in place.
                let footer = hasField ? AlertLayout.pad + metrics.buddyField + Space.gap : buddy == .answering ? metrics.buddyGlow
                    : AlertLayout.pad + (card?.mark == .answer && card?.button.isEmpty == false ? metrics.buddyField + Space.gap : 0)
                let text = max(rows, metrics.buddySymbol)
                var end = top + text
                if card?.mark == .answer, card?.button.isEmpty == false, let show = threads?.show {
                    let layout = ShowLayout(show, images: threads?.images ?? [:], below: end + Space.row, top: top, left: leading, width: width)
                    self.show = layout
                    end = layout.height - AlertLayout.pad
                }
                sourcesTop = end + Space.gap
                let pages = Self.replaces(card) ? Space.gap + AlertLayout.button
                    : card?.mark == .answer && card?.button.isEmpty == false && threads?.sources.isEmpty == false ? Space.gap + NotchLayout.stop : 0
                height = compact ? header : end + pages + footer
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
        /// The engine sends plain text. Style quantities and names without treating text as markup.
        private static let keyWords = try! NSRegularExpression(
            pattern: #"(?<![\p{L}\d])(?:[+-]?\d+(?:[.,:]\d+)*(?:[ ]?(?:%|°[CF]?|km|kg|mph|mm|cm|m|am|pm)(?!\p{L}))?|[A-Z]{2,}\b|(?<=[\p{L},]\s)\p{Lu}\p{Ll}{2,}\b)"#)

        private static func answerLines(_ text: String, room: CGFloat, isPlain: Bool) -> [NSAttributedString] {
            guard !text.isEmpty else { return [] }
            let body = NSMutableAttributedString(string: text, attributes: [.font: answerFont, .foregroundColor: Ink.barText])
            let bold = NSFont.systemFont(ofSize: TypeSize.entry, weight: .bold)
            if !isPlain { for match in keyWords.matches(in: text, range: NSRange(location: 0, length: body.length)) {
                body.addAttribute(.font, value: bold, range: match.range)
            } }
            let typesetter = CTTypesetterCreateWithAttributedString(body)
            var start = 0, lines: [NSAttributedString] = []
            while start < body.length {
                let count = CTTypesetterSuggestLineBreak(typesetter, start, room)
                guard count > 0 else { break }
                lines.append(body.attributedSubstring(from: NSRange(location: start, length: count)))
                start += count
            }
            return lines
        }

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
            case .alert, .update, .talking, .heard, .missed: []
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

        var label: String {
            switch take {
            case nil: chat ? CoreCopy.statusListening + ". " + state.message : state.message
            case .listening: CoreCopy.statusListening
            case .working(let stage): stage
            }
        }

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
            if scene == .buddy {
                let side = compact ? NotchLayout.stop : AlertLayout.button
                var right = rect.maxX - Space.gap
                var controls: [Control] = []
                func round(_ name: String, _ action: Action, _ symbol: String, selected: Bool = false) {
                    let frame = CGRect(x: right - side, y: rect.maxY - (header + side) / 2, width: side, height: side)
                    controls.append(Control(name: name, action: action, frame: frame, symbol: symbol, selected: selected))
                    right -= side + Space.tight
                }
                if case .heard = state { return [] }
                if take == .listening {
                    let stop = NotchLayout.stop
                    controls.append(Control(name: "Stop", action: .stop, frame: CGRect(x: right - stop, y: rect.maxY - (header + stop) / 2, width: stop, height: stop)))
                }
                if take == nil { round(CoreCopy.updateClose, state == .talking ? .cancel : .dismiss, "xmark") }
                if take == nil, !chat, complete || card?.mark == .list {
                    round(pinned ? CoreCopy.buddyUnpin : CoreCopy.buddyKeepOpen, .pin, pinned ? "pin.fill" : "pin", selected: pinned)
                }
                if complete, take == nil { round(CoreCopy.copy, .copyAnswer, copied ? "checkmark" : "doc.on.doc") }
                if asks {
                    let target = field.offsetBy(dx: rect.minX, dy: rect.minY).insetBy(dx: Space.tight, dy: Space.tight)
                    controls.append(Control(name: CoreCopy.buddySend, action: .send,
                                            frame: CGRect(x: target.maxX - target.height, y: target.minY, width: target.height, height: target.height),
                                            symbol: "arrow.up"))
                }
                if replaces, take == nil, let card {
                    let width = ceil(measure(card.button, buttonFont)) + 2 * StripLayout.gap
                    controls.append(Control(name: card.button, action: .step(card.step),
                                            frame: CGRect(x: rect.minX + leading, y: rect.maxY - sourcesTop - AlertLayout.button, width: width, height: AlertLayout.button), main: true))
                }
                if !sources.isEmpty {
                    var widths = sources.map { ceil(measure($0.host, buttonFont)) + 2 * Space.inset }
                    // The short names stay whole, as long as the others keep two thirds of an equal part.
                    var room = width - leading - trailing - CGFloat(sources.count - 1) * Space.small
                    let least = room / CGFloat(sources.count) * 2 / 3
                    for (place, index) in widths.indices.sorted(by: { widths[$0] < widths[$1] }).enumerated() {
                        let others = CGFloat(sources.count - place - 1)
                        if room - widths[index] < others * least { widths[index] = min(widths[index], room / (others + 1)) }
                        room -= widths[index]
                    }
                    var x = rect.minX + leading
                    for (source, width) in zip(sources, widths) {
                        controls.append(Control(name: source.label, action: .source(source.url),
                                                frame: CGRect(x: x, y: rect.maxY - sourcesTop - NotchLayout.stop, width: width, height: NotchLayout.stop),
                                                title: source.host))
                        x += width + Space.small
                    }
                }
                if conversation, let show { controls += show.controls(in: rect) }
                guard let card, !conversation else { return controls }
                var x = rect.minX + leading
                var y = rect.maxY - top - AlertLayout.content(message.count + titles.reduce(0) { $0 + $1.count })
                func button(_ name: String, _ action: Action, main: Bool = true) {
                    let width = ceil(measure(name, buttonFont)) + 2 * StripLayout.gap
                    defer { x += width + Space.small }
                    controls.append(Control(name: name, action: action, frame: CGRect(x: x, y: y, width: width, height: AlertLayout.button), main: main))
                }
                if let draft {
                    for (index, chip) in draft.chips.enumerated() {
                        let frame = CGRect(x: rect.minX + chip.frame.minX, y: rect.maxY - chip.frame.maxY, width: chip.frame.width, height: chip.frame.height)
                        controls.append(Control(name: chip.name, action: .option(index), frame: frame, selected: index == draft.chosen))
                    }
                    y = rect.maxY - draft.buttons - AlertLayout.button
                    if let allow = threads?.card?.allow { button(allow.button, .thread(.allowWriting(allow.server))) } else {
                        if !draft.draft.open.isEmpty { button(draft.draft.open, .step(.open(id: draft.draft.id))) }
                        button(draft.draft.send, .sendDraft, main: draft.draft.open.isEmpty)
                    }
                    button(draft.draft.cancel, .thread(.cancel), main: false)
                    return controls
                }
                if let show {
                    if card.canStop, take == nil { round(CoreCopy.agendaMore, .more, "ellipsis") }
                    return controls + show.controls(in: rect)
                }
                for index in card.rows.indices {
                    guard let action = threads?.opens(index) else { break }
                    let bottom = rect.maxY - top - AlertLayout.title - Space.optical - CGFloat(message.count + index + 1) * AlertLayout.row
                    let source = threads?.card.flatMap { Buddy.Source.named($0.rows[index].source)?.name } ?? ""
                    controls.append(Control(name: "\(card.rows[index].title), \(card.rows[index].when), \(source)", action: action,
                                            frame: CGRect(x: rect.minX + leading - Space.small, y: bottom,
                                                          width: width - leading - trailing + 2 * Space.small, height: AlertLayout.row), row: true))
                }
                let allow = threads?.card?.allow
                if let allow { button(allow.button, .thread(.allowWriting(allow.server))) }
                guard !card.button.isEmpty else { return controls }
                if case .update = state { button(card.button, .openUpdate) }
                else { button(card.button, .step(card.step), main: allow == nil) }
                if let answer = threads?.answer, case .open(let id) = card.step { button(answer, .thread(.answer(id)), main: false) }
                if card.canWait { button(CoreCopy.helperLater, .later, main: false) }
                if card.canStop, take == nil { round(CoreCopy.agendaMore, .more, "ellipsis") }
                return controls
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

        /// Keep text at its final position and reveal it only once the panel can hold it.
        func reveal(through bottom: CGFloat) -> CGFloat {
            min(1, max(0, (height - bottom) / Space.gap))
        }

        func fieldOpacity(_ face: Face) -> CGFloat {
            reveal(through: face.height - face.field.minY)
        }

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
    private var turn: Buddy.Turn?
    private var life = Buddy.Life()
    private var touch: BuddyTouch?
    private var movement: Task<Void, Never>?
    private var followUp: NSTextField?
    private var draftField: DraftField?
    /// What stands in the field of a draft now, by its number. It outlives a dictation.
    private var draftText: (number: UInt64, text: String)?
    /// What was typed after an answer. It outlives a dictation, and the next answer.
    private var followText = ""
    /// The live chat is open. Set by its owner before the card comes.
    var chat = false {
        didSet {
            guard chat != oldValue else { return }
            heard = ""
            // What is typed stays, also on a card that has no field otherwise.
            keepsField = !chat && !followText.isEmpty
            guard case .alert = face.state, window?.isVisible == true else { return }
            let height = intrinsicContentSize.height
            // In a chat the field keeps the keyboard for the next question. After it the keyboard goes back.
            if !chat, followText.isEmpty { endEditing() }
            change()
            changePose(face.pose, appearing: false)
            if intrinsicContentSize.height > height { onResize?() }
        }
    }
    private var keepsField = false
    /// What Buddy hears now, in the place where one would type it. Never in the field itself, whose words are typed.
    var heard = "" {
        didSet { if heard != oldValue { showPlaceholder() } }
    }
    private var copied: Task<Void, Never>?
    /// The card that the user pinned.
    private var pinned: HelperAlert?
    /// How the user holds the card: with its pin, or with words that they typed after an answer.
    var onHeld: ((_ pinned: Bool, _ words: Bool) -> Void)?
    /// The user changed the text of a draft.
    var onWritten: ((_ draft: UInt64, _ text: String) -> Void)?
    /// The text before the cursor while a field has the keyboard. Nil when it is elsewhere.
    var onKeyboard: ((String?) -> Void)?
    private var toldKeyboard: String?
    /// When the last dictation into the field was over. A key that was pressed before then was meant for it.
    private var takeEnded: TimeInterval = 0
    var take: Take? {
        didSet {
            guard take != oldValue else { return }
            if take == nil { takeEnded = ProcessInfo.processInfo.systemUptime }
            face.take = take
            changePose(face.pose, appearing: false)
            configure()
            displayed = .settled(face)
            animation?.target = displayed
            needsDisplay = true
        }
    }
    /// Set it before `show`.
    var threads: ThreadExtras? {
        didSet {
            // The field was empty since the question went out, unless the user has typed another one.
            if let again = threads?.again, again != oldValue?.again, followText.isEmpty { followText = again }
            guard let draft = threads?.card?.draft else { return }
            if draftText?.number != draft.number { draftText = (draft.number, draft.text) }
        }
    }
    /// The card needs another height while it is there.
    var onResize: (() -> Void)?
    var onFollowUp: ((String) -> Void)?
    var editing: Bool { (followUp?.currentEditor() != nil && window?.isKeyWindow == true) || draftField?.editing == true || requestingFocus }
    private var requestingFocus = false
    private var overCard = false
    private var holdsCard: Bool { face.pinned || editing || overCard }
    private var canSend: Bool { take == nil && followUp?.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false }
    private var voice: CGFloat { Waveform.strength(levels.last ?? 0) }
    private var reduced: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    private var pictureTime: Double?
    private var now: Double { pictureTime ?? CACurrentMediaTime() }

    /// The same clock drives the character, level dots and dither. Text updates do not restart it.
    private func changePose(_ pose: Buddy?, appearing: Bool) {
        guard appearing || turn?.to != pose || movement?.isCancelled == true else { return }
        movement?.cancel()
        guard let pose else { turn = nil; return }
        let time = now
        if appearing && !reduced {
            turn = .arrival(pose, at: time)
        } else {
            let from = turn?.sample(at: time, voice: voice) ?? Buddy.idle.shape()
            turn = Buddy.Turn(from: from, to: pose, start: time)
        }
        stir()
    }

    /// Keeps Buddy moving, and slowly once nothing happens any more.
    private func stir() {
        movement?.cancel()
        movement = Task { [weak self] in
            while !Task.isCancelled {
                guard let pause = self?.live() else { break }
                try? await Task.sleep(for: .seconds(pause))
            }
        }
    }

    /// Draws the next picture, and says how long it stands. Nil when nothing moves any more.
    private func live() -> Double? {
        guard let turn else { return nil }
        needsDisplay = true
        let time = CACurrentMediaTime()
        if reduced {
            return time - turn.start < DesignTokens.DurationSeconds.buddyTurn ? Double(DesignTokens.DurationMs.buddyFrame) / 1000 : nil
        }
        if let window {
            let place = buddyPlace(face, in: rect(width: displayed.width, height: displayed.height))
            life.watch(NSEvent.mouseLocation, from: window.convertPoint(toScreen: convert(place.center, to: nil)), at: time)
        }
        return life.wait(turn.to, age: max(0, time - turn.start), at: time)
    }

    /// He is small in the header until the card opens, and then comes down beside the words and grows.
    private func buddyPlace(_ face: Face, in rect: CGRect) -> (center: CGPoint, side: CGFloat, down: CGFloat) {
        let metrics = DesignTokens.Bar.self
        let small = metrics.buddyCompact, large = metrics.buddySymbol
        let t = min(1, max(0, (displayed.height - face.header) / (large + Space.small)))
        let down = t * t * (3 - 2 * t)
        let from = CGPoint(x: rect.minX + Space.gap + small / 2, y: rect.maxY - face.header / 2)
        let to = CGPoint(x: rect.minX + metrics.buddyInset + large / 2, y: rect.maxY - face.top - large / 2)
        return (CGPoint(x: from.x + down * (to.x - from.x), y: from.y + down * (to.y - from.y)), small + down * (large - small), down)
    }

    /// He can be poked and pulled on the open card. That does nothing else.
    private func placeTouch() {
        guard face.scene == .buddy, !face.compact, !face.controls(in: .zero).isEmpty else {
            touch?.removeFromSuperview()
            touch = nil
            return
        }
        let view = touch ?? BuddyTouch()
        if touch == nil {
            touch = view
            addSubview(view)
        }
        let side = DesignTokens.Bar.buddySymbol, card = rect(width: face.width, height: face.height)
        view.frame = CGRect(x: card.minX + DesignTokens.Bar.buddyInset, y: card.maxY - face.top - side, width: side, height: side)
        view.moved = { [weak self] distance in
            guard let self, !reduced else { return }
            let time = CACurrentMediaTime()
            if let distance {
                if !life.held { life.poke(at: time) }
                life.drag(by: CGVector(dx: distance.dx / side, dy: distance.dy / side))
            } else { life.release(at: time) }
            stir()
        }
        view.over = { [weak self] in self?.stir() }
    }

    #if BEHAVIOR || WALKTHROUGH
    func picture(_ transition: Buddy.Turn, at time: Double, life: Buddy.Life = .init()) {
        self.life = life
        turn = transition
        pictureTime = time
    }
    #endif
    #if BEHAVIOR
    /// Include the final panel resize, and any animation that superseded this one.
    func waitForCard() async {
        while let motion = animation?.task { await motion.value }
    }
    #endif
    var state: PillState { face.state }
    /// What the user asked, as the card shows it.
    var question: String { face.words }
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
        let threads = initial?.layers.last?.face.threads
        chat = initial?.layers.last?.face.chat == true
        face = Face(state: state, words: words, notch: initial?.layers.last?.face.notch, threads: threads, chat: chat)
        displayed = initial ?? .settled(face)
        self.levels = levels
        self.threads = threads
        draftText = threads?.card?.draft.map { ($0.number, $0.text) }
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

    private func laidOut(_ state: PillState, words: String, limit: CGFloat = PillView.size.width, notch: CGSize?) -> Face {
        var next = Face(state: state, words: words, limit: limit, notch: notch, threads: threads, draft: draftText?.text, chat: chat, field: keepsField, previous: face)
        next.take = take
        next.pinned = pinned != nil && next.card == pinned
        return next
    }

    /// Lays the bar out again for the same state, with other words, a longer time or another width.
    private func change(words: String? = nil) {
        face = laidOut(face.state, words: words ?? face.words, limit: limit, notch: notch)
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
        setAccessibilityHelp(face.source?.name)
        setAccessibilityValue(face.show?.spoken ?? (face.words.isEmpty || face.card?.mark == .answer ? nil : face.words))
        toolTip = face.label
        let controls = face.controls(in: rect(width: face.width, height: face.height))
        followPointer()
        placeTouch()
        // Keep the views that own the current mouse press and tracking areas.
        // Their hit targets follow the animated shape in reshape().
        let current = subviews.compactMap { ($0 as? PillButton)?.control }
        if case .listening = face.state, current.map(\.action) == controls.map(\.action) { return }
        if current != controls {
            subviews.compactMap { $0 as? PillButton }.forEach { $0.removeFromSuperview() }
            for control in controls {
                addSubview(PillButton(control) { [weak self] in self?.press(control.action) })
            }
        }
        if let layout = face.draft, let text = draftText?.text {
            let field = draftField ?? makeDraftField(layout.draft.title)
            field.show(text, free: layout.draft.free)
            field.frame = CGRect(x: bounds.midX - face.width / 2 + layout.text.minX, y: bounds.maxY - layout.text.maxY,
                                 width: layout.text.width, height: layout.text.height)
            field.alphaValue = displayed.alpha * displayed.reveal(through: layout.box.maxY)
            button(for: .sendDraft)?.setAccessibilityEnabled(layout.ready && take == nil)
        } else {
            endDraft()
        }
        if face.asks {
            let field = followUp ?? makeField()
            let box = face.field.offsetBy(dx: bounds.midX - face.width / 2, dy: bounds.maxY - face.height)
            let size = field.cell?.cellSize.height ?? AlertLayout.title
            field.frame = CGRect(x: box.minX + Space.row, y: round(box.midY - size / 2),
                                 width: box.width - Space.row - box.height, height: size)
            field.alphaValue = displayed.alpha * displayed.fieldOpacity(face)
            showPlaceholder()
            button(for: .send)?.setAccessibilityEnabled(canSend)
        } else {
            endEditing()
        }
    }

    /// The end of what is heard, as in a field that is typed into.
    private func showPlaceholder() {
        guard let field = followUp else { return }
        var words = Substring(heard)
        if !words.isEmpty {
            while Self.measure("…\(words)", Self.wordsFont) > field.frame.width - Space.small, let space = words.firstIndex(of: " ") {
                words = words[words.index(after: space)...]
            }
            if words.count < heard.count { words = "…" + words }
        }
        let hint = chat ? CoreCopy.chatField : CoreCopy.buddyFollowUp
        let shown = NSAttributedString(string: words.isEmpty ? hint : String(words), attributes: [.font: Self.wordsFont, .foregroundColor: words.isEmpty ? Ink.barMuted : Ink.barText])
        if field.placeholderAttributedString != shown { field.placeholderAttributedString = shown }
        if field.accessibilityLabel() != hint { field.setAccessibilityLabel(hint) }
    }

    func showCopied() {
        copied?.cancel()
        func show(_ on: Bool) {
            face.copied = on
            configure()
            displayed = .settled(face)
            animation?.target = displayed
            needsDisplay = true
        }
        show(true)
        copied = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(DesignTokens.DurationMs.confirmation))
            if !Task.isCancelled, self != nil { show(false) }
        }
    }

    private func endDraft() {
        guard let field = draftField else { return }
        draftField = nil
        field.removeFromSuperview()
        (window as? FloatingPanel)?.letGoOfKeyboard()
        tellKeyboard()
    }

    /// Takes the keyboard for a field, for a click into it.
    private func focus(_ take: () -> Void) {
        requestingFocus = true
        window?.makeKey()
        take()
        requestingFocus = false
        let center = NotificationCenter.default
        center.removeObserver(self, name: NSTextView.didChangeSelectionNotification, object: nil)
        center.addObserver(self, selector: #selector(tellKeyboard), name: NSTextView.didChangeSelectionNotification, object: window?.firstResponder)
        tellKeyboard()
        onHover?(true)
        needsDisplay = true
    }

    /// The user clicked into another app. What is typed stays, without a cursor.
    func keyboardLeft() {
        if window?.firstResponder is NSTextView { window?.makeFirstResponder(nil) }
        tellKeyboard()
        guard followUp != nil || draftField != nil else { return }
        onHover?(holdsCard)
        needsDisplay = true
    }

    @objc private func tellKeyboard() {
        var before: String?
        if editing, !requestingFocus, let text = window?.firstResponder as? NSTextView {
            let at = text.selectedRange(), whole = text.string as NSString
            before = at.length > 0 || at.location == 0 ? "" : whole.substring(with: whole.rangeOfComposedCharacterSequence(at: at.location - 1))
        }
        guard before != toldKeyboard else { return }
        toldKeyboard = before
        onKeyboard?(before)
    }

    private func tellHeld() {
        let words = face.asks ? followText : ""
        onHeld?(face.pinned, !words.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    private func makeField() -> NSTextField {
        let field = FollowUpField()
        field.focus = { [weak self] in
            guard let self else { return }
            focus { self.window?.makeFirstResponder(self.followUp) }
        }
        field.font = Self.wordsFont
        field.isBordered = false
        field.drawsBackground = false
        field.textColor = Ink.barText
        field.focusRingType = .none
        field.usesSingleLineMode = true
        field.lineBreakMode = .byClipping
        field.cell?.isScrollable = true
        field.stringValue = followText
        field.delegate = self
        addSubview(field)
        followUp = field
        return field
    }

    private func makeDraftField(_ thread: String) -> DraftField {
        let field = DraftField(label: thread)
        field.focus = { [weak self, weak field] in self?.focus { field?.edit() } }
        field.changed = { [weak self] in self?.write($0) }
        field.send = { [weak self] in self?.press(.sendDraft) }
        field.cancel = { [weak self] in self?.escape(.thread(.cancel)) }
        field.ended = { [weak self] in
            guard let self else { return }
            onHover?(holdsCard)
            needsDisplay = true
        }
        addSubview(field)
        draftField = field
        return field
    }

    /// The text of the draft is another one. The card grows and shrinks with it.
    private func write(_ text: String) {
        guard let number = draftText?.number else { return }
        draftText = (number, text)
        onWritten?(number, text)
        let height = intrinsicContentSize.height
        change()
        if intrinsicContentSize.height > height { onResize?() }
    }

    private func endEditing() {
        guard let field = followUp else { return }
        field.delegate = nil
        field.abortEditing()
        field.removeFromSuperview()
        followUp = nil
        (window as? FloatingPanel)?.letGoOfKeyboard()
        tellKeyboard()
    }

    func controlTextDidChange(_ notification: Notification) {
        followText = followUp?.stringValue ?? ""
        tellHeld()
        button(for: .send)?.setAccessibilityEnabled(canSend)
        needsDisplay = true
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        onHover?(holdsCard)
        needsDisplay = true
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)): press(.send)
        case #selector(NSResponder.cancelOperation(_:)): escape(.dismiss)
        default: return false
        }
        return true
    }

    /// Escape closes the card from inside its field, unless it was for the dictation into that field.
    private func escape(_ close: Action) {
        guard take == nil, NSApp.currentEvent.map({ $0.type != .keyDown || $0.timestamp > takeEnded }) ?? true else { return }
        press(close)
    }

    private func press(_ request: Action) {
        // The words that are being said belong into this field first.
        guard take == nil || request == .stop else { return }
        switch request {
        case .pin:
            pinned = face.pinned ? nil : face.card
            face.pinned.toggle()
            tellHeld()
            configure()
            displayed = .settled(face)
            animation?.target = displayed
            needsDisplay = true
            onHover?(holdsCard)
        case .send:
            guard let field = followUp, canSend else { return }
            let words = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            followText = ""
            onFollowUp?(words)
        case .dismiss:
            followText = ""
            action?(.dismiss)
        case .option(let index):
            if let options = face.draft?.draft.options, options.indices.contains(index) {
                if let draft = face.draft?.draft, draft.atOnce { action?(.thread(.send(draft.number, options[index]))) } else { write(options[index]) }
            }
        case .sendDraft:
            if let layout = face.draft, layout.ready, let draftText { action?(.thread(.send(layout.draft.number, draftText.text))) }
        default: action?(request)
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

    override func mouseEntered(with event: NSEvent) { if event.trackingArea === hoverArea { overCard = true; onHover?(true) } }
    override func mouseExited(with event: NSEvent) { if event.trackingArea === hoverArea { overCard = false; onHover?(holdsCard) } }

    /// Moves the bar between the notch and its place below the menu bar.
    func wrap(around notch: CGSize?) {
        guard notch != face.notch else { return }
        animation?.task.cancel()
        animation = nil
        face = laidOut(face.state, words: face.words, notch: notch)
        displayed = .settled(face)
        configure()
        reshape()
    }

    func show(_ state: PillState, words: String, levels: [Float], appearing: Bool) {
        self.levels = levels
        if case .alert(let card) = state, card != pinned { pinned = nil }
        if face.state != state { keepsField = false }
        face = laidOut(state, words: words, limit: limit, notch: notch)
        changePose(face.pose, appearing: appearing)
        configure()
        if case .alert = state { tellHeld() }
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
        movement?.cancel()
        overCard = false
        take = nil
        // A bar that goes makes room for the card that waited for it, with its pin.
        if case .alert = face.state { pinned = nil }
        keepsField = false
        endEditing()
        endDraft()
        subviews = []
        touch = nil
        life = Buddy.Life()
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
        followUp?.alphaValue = displayed.alpha * displayed.fieldOpacity(face)
        if let layout = face.draft { draftField?.alphaValue = displayed.alpha * displayed.reveal(through: layout.box.maxY) }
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
        if let notch = notch ?? (displayed.layers.last?.face.scene == .buddy ? .zero : nil) {
            drawAround(notch, rect, context)
            return
        }
        faded(displayed.alpha, context) {
            let edge = rect.insetBy(dx: Space.hairline / 2, dy: Space.hairline / 2)
            Ink.barSurface.setFill()
            Ink.barEdge.setStroke()
            let radius = min(edge.height, Self.size.height) / 2
            let shape = NSBezierPath(roundedRect: edge, xRadius: radius, yRadius: radius)
            shape.lineWidth = Space.hairline
            shape.fill()
            context.saveGState()
            shape.addClip()
            for (face, weight) in displayed.layers {
                faded(weight, context) { draw(face, in: rect, context: context) }
            }
            context.restoreGState()
            shape.stroke()
        }
    }

    /// The shape stays black to the end, since it goes into the notch. Only what stands on it fades.
    private func drawAround(_ notch: CGSize, _ rect: CGRect, _ context: CGContext) {
        let still = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        let buddy = displayed.layers.last?.face.scene == .buddy
        let fadeShape = still || notch == .zero
        faded(fadeShape ? displayed.alpha : 1, context) {
            let open = min(1, max(0, (rect.height - notch.height) / NotchLayout.drop(2)))
            let radius = buddy ? min(DesignTokens.Bar.buddyRadius, rect.height / 2)
                : NotchLayout.radius + (NotchLayout.radiusOpen - NotchLayout.radius) * open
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
            faded(fadeShape ? 1 : displayed.alpha, context) {
                for (face, weight) in displayed.layers {
                    let fit = face.scene == .buddy ? min(1, max(0, 1 - (face.width - rect.width) / (2 * Space.gap))) : 1
                    faded(weight * fit, context) { draw(face, around: notch, in: rect, context: context) }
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
            // It comes from the side, so that it fades out above the words.
            BloodPool.draw(levels, voice: displayed.voice, at: CGPoint(x: rect.minX, y: ear.y), from: .side(notch.height), in: context)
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

    private static let rise: CGImage? = {
        let columns = Int(LayoutSize.strip.width / Dither.cell)
        let rows = Int(DesignTokens.Bar.buddyGlow / Dither.cell)
        return Dither.image(columns: columns, rows: rows, inks: [Ink.bloodDeep.cgColor, Ink.blood.cgColor]) { x, y in
            let wave = 1 + 0.1 * sin(4 * .pi * Double(x) / Double(columns))
            return 0.66 * pow(Double(y + 1) / Double(rows) * wave, 2.6)
        }
    }()

    private func draw(card face: Face, context: CGContext) {
        guard let buddy = face.state.buddy else { return }
        let rect = self.rect(width: face.width, height: face.height)
        let time = now
        let still = reduced
        let age = max(0, time - (turn?.start ?? time))
        let phase = still ? 0 : age / DesignTokens.DurationSeconds.buddyPulse
        let middle = rect.maxY - face.header / 2
        let (center, side, down) = buddyPlace(face, in: rect)
        if buddy.working, !face.chat, !NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast, let rise = Self.rise {
            context.saveGState()
            context.interpolationQuality = .none
            let height = DesignTokens.Bar.buddyGlow
            let lift = round(Space.unit * (1 - cos(phase * .pi)))
            context.setAlpha(face.compact ? 0.48 : 0.74)
            context.draw(rise, in: CGRect(x: rect.midX - LayoutSize.strip.width / 2,
                                         y: bounds.maxY - displayed.height - Space.unit,
                                         width: LayoutSize.strip.width, height: height - Space.small + lift))
            context.restoreGState()
        }
        let pose = face.pose ?? buddy
        if let turn, turn.to == pose {
            if still {
                let f = min(1, max(0, age / Self.morph))
                faded(1 - f, context) { turn.from.draw(at: center, width: side, in: context) }
                faded(f, context) { pose.shape().draw(at: center, width: side, in: context) }
            } else {
                let act = life.act(pose, age: age, at: time, voice: voice)
                turn.sample(at: time, voice: voice).draw(act, at: center, width: side, in: context)
            }
        } else {
            pose.shape(voice: still ? 0 : voice).draw(at: center, width: side, in: context)
        }
        let controls = face.controls(in: rect)
        // The title moves to the edge once Buddy has left the header.
        var start = rect.minX + Space.gap + (1 - down) * (DesignTokens.Bar.buddyCompact + Space.small)
        if face.take == nil, face.source == nil, !face.conversation, !face.chat, let badge = face.state.badge {
            // What it is about, where no app says so.
            let size = DesignTokens.Bar.buddySource
            let symbol = face.card.flatMap { face.threads?.symbol($0) }
            Glyphs.draw(symbol ?? badge.symbol, color: symbol == nil ? badge.ink : Ink.buddyAnswer,
                        at: CGPoint(x: start + size / 2, y: middle), fit: size)
            start += size + Space.small
        }
        let room = rect.midX - (face.notch?.width ?? 0) / 2 - start - Space.unit
        if face.take == nil, !face.chat, let source = face.source {
            let size = DesignTokens.Bar.buddySource
            let box = CGRect(x: start, y: middle - size / 2, width: size, height: size)
            draw(source, in: box)
            let font = NSFont.systemFont(ofSize: TypeSize.control, weight: .semibold), left = room - size - Space.unit
            // Beside a camera there is room for "Claude", and the logo says the rest.
            let name = Self.measure(source.name, font) > left ? source.name.components(separatedBy: " ")[0] : source.name
            label(name, x: box.maxX + Space.unit, width: left, font: font, middle: middle)
        } else if pose == .done, face.conversation, !face.chat {
            let title = CoreCopy.agendaDone
            let chip = CGRect(x: start, y: middle - NotchLayout.stop / 2, width: Self.measure(title, Self.buttonFont) + Space.menu,
                              height: NotchLayout.stop)
            Self.glass(chip, ink: Ink.bloodBright)
            label(title, x: start + Space.inset, width: room, font: Self.buttonFont, color: Ink.bloodBright, middle: middle)
        } else {
            let title = switch pose {
            case _ where face.take != nil: face.label
            // All through a chat, because the microphone is on.
            case _ where face.chat: CoreCopy.statusListening
            case .listening: CoreCopy.statusListening
            // "Sending…" to a thread is no thought.
            case .thinking: face.card?.title ?? CoreCopy.askThinking
            case .answering: CoreCopy.buddyAnswering
            default: CoreCopy.buddyName
            }
            let font = NSFont.systemFont(ofSize: TypeSize.label, weight: .semibold)
            let fit = Self.measure(title, font) <= room ? font : NSFont.systemFont(ofSize: TypeSize.control, weight: .semibold)
            label(title, x: start, width: room, font: fit, middle: middle)
        }
        let listens = pose == .listening || (face.chat && face.take == nil)
        if pose.working || listens {
            // Copy stands left of the close button, on an answer in a chat.
            let beside = controls.filter { $0.frame.minY < middle && $0.frame.maxY > middle }.min { $0.frame.minX < $1.frame.minX }
            let end = (beside?.frame.minX ?? rect.maxX) - Space.gap
            if beside != nil {
                Ink.barControl.setFill()
                NSRect(x: end, y: middle - Space.small, width: Space.hairline, height: Space.row).fill()
            }
            if listens {
                let x = end - Space.gap - Waveform.width(Waveform.wordsCount)
                Waveform.draw(levels, count: Waveform.wordsCount, voice: still ? 0 : 1,
                              at: CGPoint(x: x, y: middle), color: Ink.bloodBright, most: NotchLayout.wave, in: context)
            } else {
                let dot = DesignTokens.Bar.buddyDot
                for i in 0..<3 {
                    let pulse = still ? 1 : 0.65 + 0.35 * cos(phase * 2 * .pi + CGFloat(i) * .pi / 2)
                    Ink.bloodBright.withAlphaComponent(pulse).setFill()
                    NSBezierPath(ovalIn: CGRect(x: end - Space.gap - CGFloat(i) * Space.small - dot,
                                                y: middle - dot / 2, width: dot, height: dot)).fill()
                }
            }
        }
        let left = rect.minX + face.leading
        let end = rect.maxX - face.trailing
        let top = rect.maxY - face.top
        if face.conversation {
            let title = top - AlertLayout.title / 2
            for (index, line) in face.visibleLines.enumerated() {
                let opacity = displayed.reveal(through: face.top + CGFloat(index + 1) * AlertLayout.title)
                label(line, x: left, width: end - left, font: Self.wordsFont,
                      color: Ink.barMuted.withAlphaComponent(opacity), middle: title - CGFloat(index) * AlertLayout.title, transcript: true)
            }
            let start = top - Face.questionHeight(face.visibleLines.count)
            for (index, text) in face.answer.enumerated() {
                let middle = start - (CGFloat(index) + 0.5) * DesignTokens.TypeSize.lineEntry
                let line = CTLineCreateWithAttributedString(text)
                context.textMatrix = .identity
                context.textPosition = CGPoint(x: left, y: round(middle - (Face.answerFont.ascender + Face.answerFont.descender) / 2))
                CTLineDraw(line, context)
            }
            drawShown(face)
        } else if let card = face.card {
            drawAlert(card, face: face, left: left, end: end, title: top - AlertLayout.title / 2)
        }
        if face.asks {
            let box = face.field.offsetBy(dx: rect.minX, dy: rect.minY)
            faded(displayed.fieldOpacity(face), context) {
                Self.glass(box, ink: editing ? Ink.bloodBright : Ink.barText, focused: editing)
            }
        }
        if let layout = face.draft {
            faded(displayed.reveal(through: layout.box.maxY), context) {
                let box = CGRect(x: rect.minX + layout.box.minX, y: rect.maxY - layout.box.maxY, width: layout.box.width, height: layout.box.height)
                Self.glass(box, ink: editing ? Ink.bloodBright : Ink.barText, focused: editing, radius: DesignTokens.Bar.buddyField / 2)
                if let problem = layout.problem {
                    label(layout.draft.problem, x: left, width: end - left, font: Face.lineFont, color: Ink.barWarning,
                          middle: rect.maxY - problem - AlertLayout.row / 2)
                }
            }
        }
        for control in controls {
            let opacity = switch control.action {
            case .send: displayed.fieldOpacity(face)
            case .source: displayed.reveal(through: face.sourcesTop + NotchLayout.stop)
            case .step where face.replaces: displayed.reveal(through: face.sourcesTop + AlertLayout.button)
            default: CGFloat(1)
            }
            faded(opacity, context) {
                PillButton.paint(control, hovered: face.hover == control.action, pressed: face.press == control.action,
                                 enabled: control.action == .stop || (take == nil && (control.action == .send ? canSend : control.action != .sendDraft || face.draft?.ready == true)), context: context)
            }
        }
    }

    fileprivate static func glass(_ box: CGRect, ink: NSColor, focused: Bool = false, radius: CGFloat? = nil) {
        let radius = radius ?? box.height / 2
        let shape = NSBezierPath(roundedRect: box, xRadius: radius, yRadius: radius)
        ink.withAlphaComponent(0.085).setFill()
        shape.fill()
        ink.withAlphaComponent(focused ? 0.75 : 0.2).setStroke()
        shape.lineWidth = Space.hairline
        shape.stroke()
    }

    private func draw(_ source: Buddy.Source, in box: CGRect) {
        if let icon = source.icon { return icon.draw(in: box) }
        Glyphs.draw(source.symbol, color: Ink.barMuted, at: CGPoint(x: box.midX, y: box.midY), fit: box.height * 0.8)
    }

    private func drawShown(_ face: Face) {
        let shown = displayed
        face.show?.draw(in: rect(width: face.width, height: face.height), lit: face.hover ?? face.press, copied: face.copied) { shown.reveal(through: $0) }
    }

    private func drawAlert(_ card: HelperAlert, face: Face, left: CGFloat, end: CGFloat, title: CGFloat) {
        let headline = Face.headline(card, room: end - left)
        if !card.what.isEmpty, headline.hasSuffix(card.what), let ink = PillState.alert(card).badge?.ink {
            // What happened has the color of what it means.
            let name = String(headline.dropLast(card.what.count)), width = Self.measure(name)
            label(name, x: left, width: end - left, middle: title)
            label(card.what, x: left + width, width: end - left - width, color: ink, middle: title)
        } else {
            label(headline, x: left, width: end - left, middle: title)
        }
        func middle(_ index: Int) -> CGFloat { title - AlertLayout.title / 2 - Space.optical - (CGFloat(index) + 0.5) * AlertLayout.row }
        for (index, line) in face.message.enumerated() {
            label(line, x: left, width: end - left, font: Face.lineFont, color: Ink.barMuted, middle: middle(index))
        }
        let threads = face.threads?.card?.rows ?? []
        let logo = threads.isEmpty ? 0 : DesignTokens.Bar.buddyRowSource + Space.small
        let whens = card.rows.map { ceil(Self.measure($0.when, Face.lineFont)) }.max() ?? 0
        // A draft has its own parts below the title, and so has what is shown.
        if face.draft != nil { return }
        if face.show != nil { return drawShown(face) }
        var above = face.message.count
        for (index, row) in card.rows.enumerated() {
            let start = left + logo + (whens > 0 ? whens + AlertLayout.whenGap : 0), middle = middle(above)
            let lines = face.titles.indices.contains(index) ? face.titles[index] : [row.title]
            above += lines.count
            let thread = threads.indices.contains(index) ? threads[index] : nil
            if let thread {
                let size = DesignTokens.Bar.buddyRowSource
                if let source = Buddy.Source.named(thread.source) { draw(source, in: CGRect(x: left, y: middle - size / 2, width: size, height: size)) }
                // The color says what the word says, and the time is beside it.
                label(thread.what, x: left + logo, width: whens, font: Face.lineFont, color: thread.state.ink, middle: middle)
                let word = Self.measure(thread.what + " ", Face.lineFont)
                label(thread.span, x: left + logo + word, width: whens - word, font: Face.lineFont, color: Ink.barMuted, middle: middle)
            } else {
                label(row.when, x: left + logo, width: whens, font: Face.lineFont, color: Ink.buddySchedule, middle: middle)
            }
            if lines.count > 1 {
                for (index, line) in lines.enumerated() { label(line, x: start, width: end - start, font: Face.lineFont, middle: middle - CGFloat(index) * AlertLayout.row) }
                continue
            }
            // The project goes before a part of the title does.
            let bare = thread?.title
            label(Self.measure(row.title, Face.lineFont) > end - start ? bare ?? row.title : row.title, x: start, width: end - start, font: Face.lineFont, color: row.when.isEmpty && !face.asksFirst ? Ink.barMuted : Ink.barText, middle: middle)
        }
    }

    private func draw(_ face: Face, in rect: CGRect, context: CGContext) {
        if face.scene == .buddy { return draw(card: face, context: context) }
        let quiet = 1 - displayed.controls
        let ink = dimmed(Ink.barText)
        func wave(_ count: Int, _ x: CGFloat) {
            BloodPool.draw(levels, voice: displayed.voice, at: CGPoint(x: x + Waveform.width(count) / 2, y: rect.minY), in: context)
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
enum Glyphs {
    private struct Symbol: Hashable {
        let name: String
        let color: NSColor
        let size: CGFloat
    }
    private static var made: [Symbol: NSImage] = [:]

    static func ink(_ name: String) -> NSColor {
        name == "checkmark" ? Ink.barSuccess : Ink.barWarning
    }

    static func draw(_ name: String, color: NSColor, at center: CGPoint, fit: CGFloat? = nil) {
        let key = Symbol(name: name, color: color, size: fit ?? TypeSize.label)
        if made[key] == nil {
            // A one-colour palette paints both the fill and the check or cross in it.
            // Tint the monochrome mask instead, preserving the symbol's cutouts.
            let config = NSImage.SymbolConfiguration(pointSize: key.size, weight: .semibold)
                .applying(.preferringMonochrome())
            guard let mask = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(config)
            else { return }
            made[key] = NSImage(size: mask.size, flipped: false) { rect in
                guard let context = NSGraphicsContext.current?.cgContext else { return false }
                context.beginTransparencyLayer(in: rect, auxiliaryInfo: nil)
                mask.draw(in: rect)
                color.setFill()
                rect.fill(using: .sourceIn)
                context.endTransparencyLayer()
                return true
            }
        }
        guard let image = made[key] else { return }
        let scale = fit.map { $0 / max(image.size.width, image.size.height) } ?? 1
        let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
        image.draw(in: CGRect(x: center.x - size.width / 2, y: center.y - size.height / 2, width: size.width, height: size.height))
    }
}

// A button cell loads the standard AppKit bezel even when this bar draws every pixel itself.
private final class FollowUpField: NSTextField {
    var focus: (() -> Void)?
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) {
        focus?()
        super.mouseDown(with: event)
    }
    override func accessibilityPerformPress() -> Bool { focus?(); return true }
}

/// Where Buddy stands on the card. The distance is nil once he is let go.
private final class BuddyTouch: NSView {
    var moved: ((CGVector?) -> Void)?
    var over: (() -> Void)?
    private var start = CGPoint.zero

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) {
        start = event.locationInWindow
        moved?(.zero)
    }
    override func mouseDragged(with event: NSEvent) {
        moved?(CGVector(dx: event.locationInWindow.x - start.x, dy: event.locationInWindow.y - start.y))
    }
    override func mouseUp(with event: NSEvent) { moved?(nil) }
    override func mouseEntered(with event: NSEvent) { over?() }
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }
}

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
    static func paint(_ control: PillView.Control, hovered: Bool, pressed: Bool, enabled: Bool = true, context: CGContext) {
        let bounds = control.frame
        context.saveGState()
        if pressed && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            context.translateBy(x: bounds.midX, y: bounds.midY)
            context.scaleBy(x: Motion.pressed, y: Motion.pressed)
            context.translateBy(x: -bounds.midX, y: -bounds.midY)
        }
        if control.row {
            if hovered || pressed {
                Ink.barText.withAlphaComponent(pressed ? 0.21 : 0.095).setFill()
                NSBezierPath(roundedRect: bounds, xRadius: Radius.badge, yRadius: Radius.badge).fill()
            }
            context.restoreGState()
            return
        }
        if let symbol = control.symbol {
            let highlighted = control.selected || (control.action == .send && enabled)
            let alpha: CGFloat = pressed || hovered ? 0.21 : 0.095
            let fill = highlighted ? Ink.blood : Ink.barText.withAlphaComponent(alpha)
            fill.setFill()
            NSBezierPath(ovalIn: bounds).fill()
            let glyph = enabled ? Ink.barText : Ink.barMuted.withAlphaComponent(DesignTokens.Motion.disabledOpacity)
            Glyphs.draw(symbol, color: glyph, at: CGPoint(x: bounds.midX, y: bounds.midY), fit: DesignTokens.Bar.buddyGlyph)
            context.restoreGState()
            return
        }
        if !enabled { context.setAlpha(DesignTokens.Motion.disabledOpacity) }
        if case .source = control.action {
            PillView.glass(bounds, ink: Ink.barText, focused: hovered || pressed)
            // The end of a long name says whose page it is.
            draw(control.title ?? "", color: hovered || pressed ? Ink.barText : Ink.barMuted, breaking: .byTruncatingHead, in: bounds.insetBy(dx: Space.inset - Space.unit, dy: 0))
            context.restoreGState()
            return
        }
        let stop = control.action == .stop
        let main = stop || control.main
        if control.selected { Ink.blood.setFill() } else { (main ? Ink.color(pressed ? GlassToken.actionPressed : hovered ? GlassToken.actionHover : GlassToken.action)
            : (hovered || pressed ? Ink.barControlHover : Ink.barControl)).setFill() }
        NSBezierPath(roundedRect: bounds, xRadius: bounds.height / 2, yRadius: bounds.height / 2).fill()
        switch control.action {
        case .stop:
            Ink.barText.setFill()
            let glyph = bounds.height == NotchLayout.stop ? NotchLayout.stopGlyph : StripLayout.stopGlyph
            NSBezierPath(roundedRect: CGRect(x: bounds.midX - glyph / 2, y: bounds.midY - glyph / 2, width: glyph, height: glyph),
                         xRadius: StripLayout.stopGlyphRadius, yRadius: StripLayout.stopGlyphRadius).fill()
        case .cancel, .dismiss:
            Glyphs.draw("xmark", color: Ink.barText, at: CGPoint(x: bounds.midX, y: bounds.midY))
        case .more:
            Glyphs.draw("ellipsis", color: Ink.barText, at: CGPoint(x: bounds.midX, y: bounds.midY))
        case .settings, .models, .undo, .copy, .copyAnswer, .step, .later, .stopKind, .openUpdate, .pin, .send, .thread, .option, .sendDraft, .source, .pickReminder, .pickFile:
            // An answer to pick can be longer than the card. The field has all of it.
            draw(control.name, color: Ink.barText, breaking: .byTruncatingTail, in: bounds)
        }
        context.restoreGState()
    }

    private static func draw(_ words: String, color: NSColor, breaking: NSLineBreakMode, in bounds: CGRect) {
        let style = NSMutableParagraphStyle()
        (style.lineBreakMode, style.alignment) = (breaking, .center)
        let text = NSAttributedString(string: words, attributes: [.font: Type.key, .foregroundColor: color, .paragraphStyle: style])
        let height = text.size().height
        text.draw(in: CGRect(x: bounds.minX + Space.unit, y: bounds.midY - height / 2, width: bounds.width - 2 * Space.unit, height: height))
    }
}
