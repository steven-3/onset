import Foundation

/// The text field the keyboard is typing into, as far as iOS shows it. `UITextDocumentProxy` in
/// the keyboard, a string in the tests.
protocol FieldAccess: AnyObject {
    /// What stands before the cursor. Apps show as little as the current sentence, and nothing at
    /// all for an empty field.
    var textBeforeCursor: String? { get }
    var selectedText: String? { get }
    /// Changes when the user moves to another field.
    var fieldID: UUID? { get }
    func insertText(_ text: String)
    func deleteBackward()
}

/// Writes words into the field while the user talks, and swaps them for the clean text at the end.
///
/// The field belongs to another app and to the user, who can type, move the cursor or send the
/// message at any moment. So a character is deleted only when it is visible before the cursor and
/// is one this dictation wrote. When that cannot be shown, nothing is deleted.
struct LiveField {
    enum Write: Equatable {
        case written
        /// The field does not show our words yet. iOS reports a change a moment after it is made.
        case waiting
        /// The words are no longer where we left them. Nothing was changed.
        case lost
    }

    /// Exactly what this dictation has in the field now, the leading space included.
    private(set) var typed = ""
    private(set) var isLost = false
    private var fieldID: UUID?
    private var spacer = ""
    private var mismatchSince: TimeInterval?
    /// How long the field may take to show what was written.
    private let patience: TimeInterval = 0.5

    /// Whether live words may go into the field. With text selected the first word would replace
    /// it, so the words wait for the end, when the user has decided to insert them.
    let writesLive: Bool

    init(field: FieldAccess, allowsLive: Bool) {
        fieldID = field.fieldID
        writesLive = allowsLive && (field.selectedText ?? "").isEmpty
        if (field.selectedText ?? "").isEmpty, let last = field.textBeforeCursor?.last,
           !last.isWhitespace, !"([{\"'“‘/@#".contains(last) {
            spacer = " "
        }
    }

    /// Makes the dictation read `text`, changing only what differs.
    mutating func write(_ text: String, to field: FieldAccess, at now: TimeInterval) -> Write {
        guard !isLost else { return .lost }
        guard field.fieldID == fieldID else { return lose() }

        let wanted = text.isEmpty ? "" : spacer + text
        guard wanted != typed else { return .written }

        let kept = zip(typed, wanted).prefix { $0 == $1 }.count
        let stale = typed.dropFirst(kept)
        guard owns(stale, in: field.textBeforeCursor ?? "") else {
            let since = mismatchSince ?? now
            mismatchSince = since
            return now - since >= patience ? lose() : .waiting
        }
        mismatchSince = nil
        for _ in stale { field.deleteBackward() }
        let added = String(wanted.dropFirst(kept))
        if !added.isEmpty { field.insertText(added) }
        typed = wanted
        return .written
    }

    /// The cursor is right behind our words, and every character about to go is visible.
    private func owns(_ stale: Substring, in before: String) -> Bool {
        if typed.isEmpty { return true }
        let (typed, before) = (Self.plainQuotes(typed), Self.plainQuotes(before))
        if before.hasSuffix(typed) { return true }
        // The app shows less than we wrote. All it shows must be ours, and must cover `stale`.
        return !before.isEmpty && typed.hasSuffix(before) && before.count >= stale.count
    }

    /// Apps turn straight quotes into curly ones as they are inserted. Still our characters.
    private static func plainQuotes(_ text: String) -> String {
        String(text.map { "‘’".contains($0) ? "'" : "“”".contains($0) ? "\"" : $0 })
    }

    private mutating func lose() -> Write {
        isLost = true
        return .lost
    }
}
