import Foundation

/// The note that the words of one dictation go into, written again whenever they change. The user may
/// change or delete it meanwhile: then the words follow it, or get a note of their own, and nothing of
/// theirs is overwritten or brought back.
struct NoteInProgress: Equatable {
    private(set) var piece: NotePiece
    /// The note as it was written last.
    private var written: Note?

    init(_ piece: NotePiece) { self.piece = piece }

    /// False when the note could not be written.
    mutating func write(_ words: String, to notes: Notes) -> Bool {
        let there = notes[piece.note.id]
        if there != written ?? (piece.isNew ? nil : piece.note) {
            piece = there.map { NotePiece(in: $0) } ?? NotePiece()
        }
        let note = piece.note(saying: words)
        guard note != written else { return true }
        guard (try? notes.save(note)) != nil else { return false }
        written = note
        return true
    }

    /// The note is again what it was before the dictation, unless it is no longer what was written.
    mutating func takeBack(from notes: Notes) {
        guard let written, notes[written.id] == written else { return }
        if piece.isNew { try? notes.delete(written.id) } else { try? notes.save(piece.note) }
        self.written = nil
    }

    /// Where the words of another dictation go after this one.
    var next: NotePiece { piece.isNew ? NotePiece() : NotePiece(in: written ?? piece.note) }
}
