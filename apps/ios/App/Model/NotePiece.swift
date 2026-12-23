import Foundation

/// The words of one dictation on their way into a note. The note can be written again and again
/// while they change, and stays what it was around them.
struct NotePiece: Equatable {
    /// As it was before the first word.
    let note: Note
    let isNew: Bool
    private let before: String
    private let after: String

    /// A note of its own.
    init() { (note, isNew, before, after) = (Note(text: ""), true, "", "") }

    /// At the cursor, or without one at the end, on a new line.
    init(in note: Note, at cursor: Int? = nil) {
        (self.note, isNew) = (note, false)
        guard let cursor else {
            before = note.text.isEmpty || note.text.last?.isNewline == true ? note.text : note.text + "\n"
            after = ""
            return
        }
        let (start, end) = (note.text.prefix(cursor), note.text.dropFirst(cursor))
        let space = LiveField.spaces(before: start.last, after: end.first)
        (before, after) = (start + space.before, space.after + end)
    }

    func note(saying words: String) -> Note {
        var note = note
        note.text = before + words + after
        return note
    }

    /// How many characters into the note `words` end.
    func end(of words: String) -> Int { (before + words).count }
}
