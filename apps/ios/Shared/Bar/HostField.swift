import Foundation

/// The text field under the keyboard, with what the bar needs beyond `FieldAccess`.
protocol HostField: FieldAccess {
    /// Words may be written and rewritten while the user talks. Not in one-time codes, card
    /// numbers, or a field that does not show the keyboard its text.
    var takesLiveWords: Bool { get }
    /// Passwords, one-time codes and card numbers. Nothing said here is saved, or offered elsewhere.
    var isPrivate: Bool { get }
}

extension FieldAccess {
    func apply(_ edit: TextEdit) {
        for _ in 0..<edit.delete { deleteBackward() }
        if !edit.insert.isEmpty { insertText(edit.insert) }
    }
}

/// The text before the cursor as it will be once the field catches up. iOS reports a change a
/// moment after it was made, and a fast typist presses the next keys within that moment.
struct TypedContext {
    /// What the field may still report on its way to `expected`, oldest first.
    private var past: [String] = []
    private var expected = ""
    private var until: TimeInterval = 0
    private let patience: TimeInterval = 0.3

    func before(_ reported: String?, at now: TimeInterval) -> String {
        let reported = reported ?? ""
        return now < until && past.contains(reported) ? expected : reported
    }

    mutating func applied(_ edit: TextEdit, reported: String?, at now: TimeInterval) {
        let reported = reported ?? ""
        if now >= until || !past.contains(reported) { (past, expected) = ([], reported) }
        for step in edit.steps {
            past.append(expected)
            expected = String(expected.dropLast(step.delete)) + step.insert
        }
        until = now + patience
    }

    /// The field shows what was typed, or has not caught up yet. Anything else is news.
    func explains(_ reported: String?, at now: TimeInterval) -> Bool {
        guard !past.isEmpty else { return false }
        let reported = reported ?? ""
        if now < until, past.contains(where: { $0 == reported || !reported.isEmpty && $0.hasSuffix(reported) }) {
            return true
        }
        return reported.isEmpty ? expected.isEmpty : expected.hasSuffix(reported)
    }

    /// The cursor moved: what was typed says nothing about what stands before it now.
    mutating func forget() { past = [] }
}
