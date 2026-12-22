import Foundation

/// From keys to text: asks the typing engine what a key means here, and does it.
final class KeyTyping {
    private let field: ProxyField
    private let engine: TypingEngine
    private let bar: BarModel
    private var context = TypedContext()
    /// The keys follow what the engine expects next.
    var onChange: (TypingEngine) -> Void = { _ in }

    init(field: ProxyField, engine: TypingEngine, bar: BarModel) {
        (self.field, self.engine, self.bar) = (field, engine, bar)
    }

    private var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    func press(_ event: KeyEvent) {
        // First: a running dictation lets go of the field before the key changes it.
        bar.handle(.typed)
        if case .moveCursor(let offset) = event {
            field.moveCursor(by: offset)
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
        if !context.explains(before, at: now) {
            context.forget()
            engine.contextChanged(before: before ?? "", after: field.textAfterCursor ?? "")
        }
        show()
    }

    private func apply(_ edit: TextEdit) {
        let reported = field.textBeforeCursor
        field.apply(edit)
        context.applied(edit, reported: reported, at: now)
        show()
    }

    private func show() {
        let hasText = !context.before(field.textBeforeCursor, at: now).isEmpty
        bar.suggestions = engine.rules.corrects && hasText ? engine.suggestions : []
        onChange(engine)
    }
}
