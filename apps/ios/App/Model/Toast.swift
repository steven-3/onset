import Foundation

/// A line at the bottom that says what just happened, and may offer to take it back.
struct Toast: Identifiable {
    enum Kind {
        case cancelled, dictationDeleted, wordDeleted, noteDeleted
        /// A dictation became a note: with clean text, by an interruption, or as it was spoken.
        case noteCopied, noteInterrupted, noteAsSpoken
    }

    let id = UUID()
    let kind: Kind
    var takeBack: (() -> Void)?

    /// What it offers goes wrong once the note is changed.
    var isAboutNewNote: Bool { [.noteCopied, .noteInterrupted, .noteAsSpoken].contains(kind) }
}
