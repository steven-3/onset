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
    private var context = TypedContext()
    /// The text before the return that follows it. The field may report it on the way.
    private var halfway: (text: String, until: TimeInterval)?
    /// Changes that wait for a turn of their own.
    private var waiting: [() -> Void] = []
    /// The keys follow what the engine expects next.
    var onChange: (TypingEngine) -> Void = { _ in }

    init(field: any TypingField, engine: TypingEngine, bar: BarModel) {
        (self.field, self.engine, self.bar) = (field, engine, bar)
    }

    private var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    func press(_ event: KeyEvent) {
        // First: a running dictation lets go of the field before the key changes it. Shift never does.
        if case .shift = event {} else { bar.handle(.typed) }
        if case .moveCursor(let offset) = event {
            write([{ [field] in field.moveCursor(by: offset) }])
            context.forget()
            return
        }
        let before = context.before(field.textBeforeCursor, at: now)
        let edit = engine.edit(for: event, before: before, after: field.textAfterCursor ?? "")
        // Shift, or a swipe still going on: nothing for the field.
        if edit == TextEdit() { show() } else { apply(edit) }
    }

    func choose(_ suggestion: Suggestion) {
        bar.handle(.typed)
        apply(engine.edit(choosing: suggestion, before: context.before(field.textBeforeCursor, at: now)))
    }

    /// Another field, or one that asks for something else now.
    func readRules() {
        if let rules = field.rules, rules != engine.rules { engine.rules = rules }
    }

    /// The field reports a change. Most of them are our own keys coming back.
    func fieldChanged() {
        let before = field.textBeforeCursor
        if !context.explains(before, at: now), !isHalfway(before) {
            context.forget()
            engine.contextChanged(before: before ?? "", after: field.textAfterCursor ?? "")
        }
        show()
    }

    private func apply(_ edit: TextEdit) {
        let reported = field.textBeforeCursor, before = context.before(reported, at: now), steps = edit.steps
        halfway = steps.count > 1 ? (before.dropLast(steps[0].delete) + steps[0].insert, now + 0.3) : nil
        write(steps.map { step in { [field] in field.apply(step) } })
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

    private func isHalfway(_ reported: String?) -> Bool {
        guard let halfway, now < halfway.until, let reported, !reported.isEmpty else { return false }
        return halfway.text.hasSuffix(reported)
    }

    private func show() {
        let hasText = !context.before(field.textBeforeCursor, at: now).isEmpty
        bar.suggestions = engine.rules.corrects && hasText ? engine.suggestions : []
        onChange(engine)
    }
}
