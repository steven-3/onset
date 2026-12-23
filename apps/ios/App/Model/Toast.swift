import Foundation

/// A line at the bottom that says what just happened and offers to take it back.
struct Toast: Identifiable {
    enum Kind { case cancelled, dictationDeleted, wordDeleted, noteDeleted }

    let id = UUID()
    let kind: Kind
    let takeBack: () -> Void
}
