import Foundation

/// The text field under the keyboard, with what the bar needs beyond `FieldAccess`.
protocol HostField: FieldAccess {
    var textAfterCursor: String? { get }
    /// Words may be written and rewritten while the user talks. Not in one-time codes, card
    /// numbers, or a field that does not show the keyboard its text.
    var takesLiveWords: Bool { get }
    /// Passwords and the like. Nothing said here is saved.
    var isPrivate: Bool { get }
}

extension FieldAccess {
    func apply(_ edit: TextEdit) {
        for _ in 0..<edit.delete { deleteBackward() }
        if !edit.insert.isEmpty { insertText(edit.insert) }
    }
}

/// The text before the cursor as it will be once the field catches up. iOS reports a change a
/// moment after it was made, and a fast typist presses the next key within that moment.
struct TypedContext {
    private var stale: String?
    private var expected = ""
    private var until: TimeInterval = 0
    private let patience: TimeInterval = 0.3

    func before(_ reported: String?, at now: TimeInterval) -> String {
        let reported = reported ?? ""
        return reported == stale && now < until ? expected : reported
    }

    mutating func applied(_ edit: TextEdit, reported: String?, at now: TimeInterval) {
        let before = before(reported, at: now)
        stale = reported ?? ""
        expected = String(before.dropLast(edit.delete)) + edit.insert
        until = now + patience
    }

    /// The field shows what was typed, or has not caught up yet. Anything else is news.
    func explains(_ reported: String?, at now: TimeInterval) -> Bool {
        guard let stale else { return false }
        let reported = reported ?? ""
        return now < until && reported == stale
            || (reported.isEmpty ? expected.isEmpty : expected.hasSuffix(reported))
    }

    /// The cursor moved: what was typed says nothing about what stands before it now.
    mutating func forget() { stale = nil }
}
