import Foundation

/// The text field the keyboard is typing into, as far as iOS shows it. `UITextDocumentProxy` in
/// the keyboard, a string in the tests.
protocol FieldAccess: AnyObject {
    /// What stands before the cursor. Apps show as little as the current sentence, and nothing at
    /// all for an empty field.
    var textBeforeCursor: String? { get }
    var textAfterCursor: String? { get }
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
        /// The field does not show our words yet, or shows only the end of what has to go. iOS
        /// reports a change a moment after it is made.
        case waiting
        /// The words are no longer where we left them, or cannot be taken back safely. Nothing more
        /// was changed.
        case lost
    }

    /// Exactly what this dictation has in the field now, the spaces around it included.
    private(set) var typed = ""
    private(set) var isLost = false
    /// Some of our words were taken out, and what belongs in their place is not there yet.
    var isCut: Bool { cut != nil }

    private var cut: (at: TimeInterval, shown: String)?
    private let fieldID: UUID?
    private var spaceBefore = ""
    private var spaceAfter = ""
    /// What stood behind the cursor at the start.
    private let after: String
    private var mismatchSince: TimeInterval?
    /// How long the field may take to show what was written.
    private let patience: TimeInterval = 0.5

    /// Whether live words may go into the field. With text selected the first word would replace
    /// it, so the words wait for the end, when the user has decided to insert them.
    let writesLive: Bool

    init(field: FieldAccess, allowsLive: Bool) {
        let isSelecting = !(field.selectedText ?? "").isEmpty
        fieldID = field.fieldID
        after = field.textAfterCursor ?? ""
        writesLive = allowsLive && !isSelecting
        (spaceBefore, spaceAfter) = Self.spaces(
            before: isSelecting ? nil : field.textBeforeCursor?.last, after: after.first)
    }

    /// What keeps words apart from the text they are put into.
    static func spaces(before last: Character?, after next: Character?) -> (before: String, after: String) {
        let needsBefore = last.map {
            !$0.isWhitespace && !$0.needsNoSpaces && !"([{\"'“‘/@#".contains($0)
        } ?? false
        let needsAfter = next.map { ($0.isLetter || $0.isNumber) && !$0.needsNoSpaces } ?? false
        return (needsBefore ? " " : "", needsAfter ? " " : "")
    }

    /// Makes the dictation read `text`, changing only what differs. `isLast`: these are not the
    /// words so far but the ones to stay, so they keep their distance from the word behind them.
    mutating func write(
        _ text: String, to field: FieldAccess, at now: TimeInterval, isLast: Bool = false
    ) -> Write {
        guard !isLost else { return .lost }
        guard field.fieldID == fieldID else { return lose() }

        let wanted = text.isEmpty ? "" : spaceBefore + text + (isLast ? spaceAfter : "")
        guard wanted != typed else { return done(wanted) }

        let kept = zip(typed, wanted).prefix { $0 == $1 }.count
        let stale = typed.count - kept
        guard !typed.suffix(stale).contains(where: \.isDeletedInPieces) else { return lose() }

        if !typed.isEmpty {
            let shown = field.textBeforeCursor ?? ""
            // The report from before the last cut, most likely. It says nothing about now.
            if let cut, shown == cut.shown, now - cut.at < 0.3 { return .waiting }
            let ours = visible(in: field)
            guard ours > 0, ours >= stale || (field.textAfterCursor ?? "") == after else {
                let since = mismatchSince ?? now
                mismatchSince = since
                return now - since >= patience ? lose() : .waiting
            }
            mismatchSince = nil
            for _ in 0..<min(ours, stale) { field.deleteBackward() }
            if ours < stale {
                // The app shows only the end of what has to go. It shows more once that is gone.
                typed.removeLast(ours)
                cut = (now, shown)
                return .waiting
            }
        }
        let added = String(wanted.dropFirst(kept))
        if !added.isEmpty { field.insertText(added) }
        return done(wanted)
    }

    /// Looks for the words once more, because the user asked for them.
    mutating func lookAgain() { (isLost, mismatchSince) = (false, nil) }

    private mutating func done(_ wanted: String) -> Write {
        (typed, cut) = (wanted, nil)
        return .written
    }

    /// How many characters right before the cursor are visible and ours. Apps may show less than
    /// we wrote, and then all they show must be ours.
    private func visible(in field: FieldAccess) -> Int {
        // Deleting would take the selection first.
        guard (field.selectedText ?? "").isEmpty else { return 0 }
        let (typed, before) = (Self.plainQuotes(typed), Self.plainQuotes(field.textBeforeCursor ?? ""))
        if before.hasSuffix(typed) { return typed.count }
        return typed.hasSuffix(before) ? before.count : 0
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

extension Character {
    /// In Hindi, Thai and scripts like them iOS takes back one vowel or tone mark at a time, so
    /// nobody can say how much of such a character a backspace leaves.
    var isDeletedInPieces: Bool {
        unicodeScalars.count > 1 && unicodeScalars.contains { (0x0590...0x194F).contains($0.value) }
    }

    /// Thai, Lao, Burmese, Khmer, Chinese and Japanese put no spaces between words.
    fileprivate var needsNoSpaces: Bool {
        guard let first = unicodeScalars.first?.value else { return false }
        return [0x0E00...0x0EFF, 0x1000...0x109F, 0x1780...0x17FF, 0x2E80...0x9FFF, 0xF900...0xFAFF, 0xFF00...0xFFEF]
            .contains { $0.contains(first) }
    }
}
