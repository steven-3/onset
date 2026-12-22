import OnsetText

/// Stand-in: types what is pressed. The real one comes from the keys’ branch, at this path.
final class TypingEngine: Typing {
    init(vocabulary: [Term]) {}
    let suggestions: [Suggestion] = []
    let isShifted = false
    let isCapsLocked = false

    func edit(for event: KeyEvent, before: String, after: String) -> TextEdit {
        switch event {
        case .character(let text, _): TextEdit(insert: text)
        case .space: TextEdit(insert: " ")
        case .returnKey: TextEdit(insert: "\n")
        case .deleteCharacter, .deleteWord: TextEdit(delete: 1)
        case .moveCursor, .swipe, .show, .resize: TextEdit()
        }
    }
    func edit(choosing suggestion: Suggestion, before: String) -> TextEdit { TextEdit(insert: suggestion.text) }
    func contextChanged(before: String, after: String) {}
}
