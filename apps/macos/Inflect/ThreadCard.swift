import AppKit
import InflectCore

/// What the Buddy card shows of T3 Code, and of Claude Code and Codex in a terminal, beside its alert: threads to open or to choose from, a message before it is
/// sent, and the button that asks for permission to write. blood/engine/helper/threads.blood decides all of it.
struct ThreadExtras: Equatable {
    var card: FfiThreadCard?
    /// The word on the button that answers the thread of the alert, where that is possible.
    var answer: String?
    /// A question that the user typed and that got no answer. It goes back into a field, on this card.
    var again: String
    /// The pages that the answer cites.
    var sources: [FfiSource]
    /// What the card shows below its title, see ShowCard.swift.
    var show: FfiShow?
    /// The pictures in it, by their address.
    var images: [String: CGImage] = [:]

    init(card: FfiThreadCard? = nil, answer: String? = nil, again: String = "", sources: [FfiSource] = [], show: FfiShow? = nil) {
        (self.card, self.answer, self.again, self.sources, self.show) = (card, answer, again, sources, show)
    }

    init(_ view: FfiThreadsView, beside alert: HelperAlert?, images: [String: CGImage] = [:]) {
        (card, again, sources, show, self.images) = (view.card, view.again, view.sources, view.show, images)
        if card == nil, alert?.mark == .waiting, case .open(let id)? = alert?.step, view.answerable.contains(id) { answer = view.answer }
    }

    /// A thread or a message is no schedule and no question.
    func symbol(_ alert: HelperAlert) -> String? {
        guard let card else { return show?.symbol }
        // The question of another app keeps the mark of a question.
        if card.draft?.atOnce == true { return nil }
        return card.draft != nil ? "paperplane.fill" : alert.mark == .list ? "bubble.left.and.bubble.right.fill" : nil
    }

    func opens(_ index: Int) -> PillView.Action? {
        guard let card, card.rows.indices.contains(index) else { return nil }
        let id = card.rows[index].id
        return card.picks ? .thread(.pick(id)) : .step(.open(id: id))
    }
}

extension FfiThreadState {
    /// Of its word: what waits is orange, what has ended green or red, and all others are quiet.
    var ink: NSColor {
        switch self {
        case .waiting: Ink.buddyWaitingWord
        case .finished: Ink.barSuccess
        case .failed: Ink.buddyFailureWord
        case .working, .stopped, .idle: Ink.barMuted
        }
    }
}

extension FfiThreadDraft {
    /// Between the title and the text: why it did not go out, then what the thread asked, else its project.
    var about: [String] { [note, question.isEmpty && note.isEmpty ? place : question].filter { !$0.isEmpty } }
}

/// Where the parts of a draft stand, from the top left corner of the card.
struct DraftLayout {
    let draft: FfiThreadDraft
    /// What the thread asked, else its project.
    let about: [String]
    let chips: [(name: String, frame: CGRect)]
    let box: CGRect
    let text: CGRect
    let problem: CGFloat?
    let buttons: CGFloat
    let height: CGFloat
    /// The answer that is in the text.
    let chosen: Int?
    let ready: Bool

    static let font = PillView.wordsFont
    static let pad = Space.small
    /// Longer text scrolls.
    private static let most: CGFloat = 8

    static func textHeight(_ text: String, width: CGFloat) -> CGFloat {
        let line = ceil(font.ascender - font.descender + font.leading)
        let whole = NSAttributedString(string: text.isEmpty ? " " : text, attributes: [.font: font])
            .boundingRect(with: CGSize(width: width, height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin, .usesFontLeading]).height
        // The empty line behind a break at the end is not measured.
        return min(most * line, ceil(whole) + (text.hasSuffix("\n") ? line : 0))
    }

    init(_ draft: FfiThreadDraft, text: String, top: CGFloat, left: CGFloat, room: CGFloat, about: [String]) {
        self.draft = draft
        self.about = about
        var y = top + AlertLayout.title + (about.isEmpty ? 0 : Space.optical + CGFloat(about.count) * AlertLayout.row)
        var chips: [(String, CGRect)] = []
        if !draft.options.isEmpty {
            y += AlertLayout.gap
            var x = left
            for name in draft.options {
                let width = min(room, ceil(PillView.measure(name, Type.key)) + 2 * StripLayout.gap)
                if x > left, x + width > left + room { (x, y) = (left, y + AlertLayout.button + Space.small) }
                chips.append((name, CGRect(x: x, y: y, width: width, height: AlertLayout.button)))
                x += width + Space.small
            }
            y += AlertLayout.button
        }
        self.chips = chips
        chosen = draft.options.firstIndex(of: text)
        y += AlertLayout.gap
        let tall = Self.textHeight(text, width: room - 2 * Space.row) + 2 * Self.pad
        box = CGRect(x: left, y: y, width: room, height: max(DesignTokens.Bar.buddyField, tall))
        // On a whole point: from a half one, a screen without Retina cuts the last row of its letters.
        self.text = CGRect(x: left + Space.row, y: y + floor((box.height - tall) / 2) + Self.pad, width: room - 2 * Space.row, height: tall - 2 * Self.pad)
        y = box.maxY
        problem = draft.problem.isEmpty ? nil : y + Space.unit
        if problem != nil { y += Space.unit + AlertLayout.row }
        buttons = y + AlertLayout.gap
        height = buttons + AlertLayout.button + AlertLayout.pad
        ready = !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && (draft.free || chosen != nil)
    }
}

/// The text of a draft, as many lines as it needs. Return sends it, as in the follow-up field, and Shift or Option
/// with Return starts a new line.
final class DraftField: NSScrollView, NSTextViewDelegate {
    private final class Text: NSTextView {
        var focus: (() -> Void)?
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
        /// As the rest of the card. Smoothing makes light text on black a weight heavier.
        override func draw(_ dirtyRect: NSRect) {
            NSGraphicsContext.current?.cgContext.setShouldSmoothFonts(false)
            super.draw(dirtyRect)
        }
        override func mouseDown(with event: NSEvent) {
            if isEditable { focus?() }
            super.mouseDown(with: event)
        }
        override func accessibilityPerformPress() -> Bool {
            if isEditable { focus?() }
            return isEditable
        }
    }

    private let field = Text(usingTextLayoutManager: false)
    var changed: ((String) -> Void)?
    var send: (() -> Void)?
    var cancel: (() -> Void)?
    var ended: (() -> Void)?
    var focus: (() -> Void)? { didSet { field.focus = focus } }
    var editing: Bool { field.window != nil && field.window?.firstResponder === field && field.window?.isKeyWindow == true }

    init(label: String) {
        super.init(frame: .zero)
        drawsBackground = false
        borderType = .noBorder
        hasVerticalScroller = true
        scrollerStyle = .overlay
        autohidesScrollers = true
        // Plain words: nothing may change what stands on the card.
        field.isRichText = false
        field.isAutomaticQuoteSubstitutionEnabled = false
        field.isAutomaticDashSubstitutionEnabled = false
        field.isAutomaticTextReplacementEnabled = false
        field.isAutomaticSpellingCorrectionEnabled = false
        field.isContinuousSpellCheckingEnabled = false
        field.allowsUndo = true
        field.drawsBackground = false
        field.font = DraftLayout.font
        field.textColor = Ink.barText
        field.insertionPointColor = Ink.barText
        field.textContainerInset = .zero
        field.textContainer?.lineFragmentPadding = 0
        field.textContainer?.widthTracksTextView = true
        field.isVerticallyResizable = true
        field.autoresizingMask = .width
        field.setAccessibilityLabel(label)
        field.delegate = self
        documentView = field
    }

    required init?(coder: NSCoder) { nil }

    func show(_ text: String, free: Bool) {
        field.isEditable = free
        field.isSelectable = free
        if field.string != text { field.string = text }
    }

    func edit() { window?.makeFirstResponder(field) }

    func textDidChange(_ notification: Notification) { changed?(field.string) }
    func textDidEndEditing(_ notification: Notification) { ended?() }

    func textView(_ view: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            if NSApp.currentEvent?.modifierFlags.contains(.shift) == true { view.insertNewlineIgnoringFieldEditor(nil) } else { send?() }
        case #selector(NSResponder.cancelOperation(_:)): cancel?()
        default: return false
        }
        return true
    }
}
