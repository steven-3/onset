import Foundation

/// From keys to text: asks the typing engine what a key means here, and does it.
final class KeyTyping {
    private let field: ProxyField
    private let engine: any Typing
    private let bar: BarModel
    private var context = TypedContext()
    /// The keys follow shift, and the bar has new suggestions.
    var onChange: () -> Void = {}

    init(field: ProxyField, engine: any Typing, bar: BarModel) {
        (self.field, self.engine, self.bar) = (field, engine, bar)
    }

    var isShifted: Bool { engine.isShifted }
    var isCapsLocked: Bool { engine.isCapsLocked }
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
        apply(plainEdit(for: event) ?? engine.edit(for: event, before: before, after: field.textAfterCursor ?? ""))
    }

    func choose(_ suggestion: Suggestion) {
        bar.handle(.typed)
        apply(engine.edit(choosing: suggestion, before: context.before(field.textBeforeCursor, at: now)))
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

    /// In fields that take no corrections, a word ends as it was typed.
    private func plainEdit(for event: KeyEvent) -> TextEdit? {
        guard !field.takesCorrections else { return nil }
        switch event {
        case .space: return TextEdit(insert: " ")
        case .returnKey: return TextEdit(insert: "\n")
        case .character(let text, _) where !text.allSatisfy(\.isLetter): return TextEdit(insert: text)
        default: return nil
        }
    }

    private func show() {
        let hasText = !context.before(field.textBeforeCursor, at: now).isEmpty
        bar.suggestions = field.takesCorrections && hasText ? engine.suggestions : []
        onChange()
    }
}
