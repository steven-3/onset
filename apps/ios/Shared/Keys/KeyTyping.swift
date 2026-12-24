import Foundation

/// The text field as the keys need it.
protocol TypingField: HostField {
    /// What it asks of typing. Nil while there is no field.
    var rules: FieldRules? { get }
    func moveCursor(by offset: Int)
}

/// From keys to text: asks the typing engine what a key means here, and does it.
final class KeyTyping {
    private let field: any TypingField
    private let engine: TypingEngine
    private let bar: BarModel
    private let clock: () -> TimeInterval
    private var context = TypedContext()
    /// Changes that wait for a turn of their own.
    private var waiting: [() -> Void] = []
    /// While a finger moves the cursor.
    private var cursor: (path: CursorPath, time: TimeInterval)?
    private var lastSpace = -TimeInterval.infinity
    private var isSwiping = false
    /// Off in the setting "Auto-correction": every word stays as typed.
    var corrects = true
    /// Off in the setting "Auto-capitalization": a capital only when the user asks for one.
    var capitalizes = true
    /// The keys follow what the engine expects next.
    var onChange: (TypingEngine) -> Void = { _ in }

    init(
        field: any TypingField, engine: TypingEngine, bar: BarModel,
        clock: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime }
    ) {
        (self.field, self.engine, self.bar, self.clock) = (field, engine, bar, clock)
    }

    private var now: TimeInterval { clock() }

    /// What the field says stands before the cursor.
    private var reported: String? {
        let text = field.textBeforeCursor
        if text?.isEmpty == false { engine.fieldShowsText = true }
        return text
    }

    func press(_ event: KeyEvent) {
        // First: a running dictation lets go of the field before the key changes it. Shift never does.
        if case .shift = event {} else { bar.handle(.typed) }
        isSwiping = if case .swipe(_, isFinal: false) = event { true } else { false }
        switch event {
        case .moveCursor(let steps): return move { $0.move(by: steps) }
        case .moveLines(let lines): return move { $0.move(lines: lines) }
        default: cursor = nil
        }
        if event.isSpace {
            if now - lastSpace > KeyTiming.doubleSpace { engine.forgetSpace() }
            lastSpace = now
        }
        let before = context.before(reported, at: now)
        let edit = engine.edit(for: event, before: before, after: field.textAfterCursor ?? "")
        // Shift, or a swipe still going on: nothing for the field.
        if edit == TextEdit() { show() } else { apply(edit) }
    }

    private func move(_ step: (inout CursorPath) -> Int) {
        // After a rest iOS knows better where the cursor is.
        var path = cursor.flatMap { now - $0.time < 0.4 ? $0.path : nil }
            ?? CursorPath(before: field.textBeforeCursor ?? "", after: field.textAfterCursor ?? "")
        let offset = step(&path)
        cursor = (path, now)
        write([{ [field] in field.moveCursor(by: offset) }])
        context.forget()
    }

    /// There is text before the cursor, also what iOS has not reported yet.
    var hasTextBefore: Bool { !context.before(field.textBeforeCursor, at: now).isEmpty }

    func choose(_ suggestion: Suggestion) {
        bar.handle(.typed)
        apply(engine.edit(choosing: suggestion, before: context.before(reported, at: now)))
    }

    /// Another field, or one that asks for something else now.
    func readRules() {
        guard var rules = field.rules else { return }
        if !corrects { rules.correctsByItself = false }
        if !capitalizes { rules.capitals = .none }
        if rules != engine.rules { engine.rules = rules }
    }

    /// The field reports a change. Most of them are our own keys coming back.
    func fieldChanged() {
        let before = reported
        if !context.explains(before, at: now) {
            context.forget()
            engine.contextChanged(before: before ?? "", after: field.textAfterCursor ?? "")
        }
        show()
    }

    private func apply(_ edit: TextEdit) {
        let reported = field.textBeforeCursor
        write(edit.steps.map { step in { [field] in field.apply(step) } })
        context.applied(edit, reported: reported, at: now)
        show()
    }

    /// iOS hands over everything from one turn of the main queue as one text, and a return in it
    /// would not search or send. So each change after the first has its own turn, in order.
    private func write(_ changes: [() -> Void]) {
        let isBusy = !waiting.isEmpty
        waiting += changes
        if !isBusy { writeNext() }
    }

    private func writeNext() {
        waiting.removeFirst()()
        if !waiting.isEmpty { DispatchQueue.main.async { self.writeNext() } }
    }

    private func show() {
        bar.suggestions = engine.rules.corrects && (hasTextBefore || isSwiping) ? engine.suggestions : []
        onChange(engine)
    }
}
