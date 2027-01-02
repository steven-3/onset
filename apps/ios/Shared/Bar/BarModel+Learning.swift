import Foundation
import OnsetText

/// What was inserted last, followed while the keyboard stays: somebody who puts a name right in it
/// shows how it is spelled. The rules decide what is a name (`learnFromField`). Off while
/// dictations are not saved, and never in a private field.
struct FollowedText {
    let inserted: String
    let fieldID: UUID
    let until: TimeInterval
    /// Around the cursor, once the field shows what was inserted.
    var then: (before: String, after: String)?
    var last: (before: String, after: String)?
}

/// A word learned by itself, and what the vocabulary had in its place.
struct LearnedName: Equatable, Sendable {
    var term: Term
    var before: Term?
}

extension BarModel {
    /// Names are corrected soon or never.
    private static let followFor: TimeInterval = 180

    func follow(_ take: Take) {
        followed = nil
        let text = (take.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard parts.preferences.learnFromEdits, parts.preferences.saveHistory, !take.isPrivate, !parts.field.isPrivate,
              !text.isEmpty, let id = parts.field.fieldID else { return }
        followed = FollowedText(inserted: text, fieldID: id, until: now + Self.followFor)
        lookForName()
    }

    /// The text or the cursor changed, whoever did it.
    func lookForName() {
        guard var followed else { return }
        guard now < followed.until, parts.field.fieldID == followed.fieldID, !parts.field.isPrivate else {
            self.followed = nil
            return
        }
        guard (parts.field.selectedText ?? "").isEmpty else { return }
        let (before, after) = (parts.field.textBeforeCursor ?? "", parts.field.textAfterCursor ?? "")
        if let last = followed.last, last == (before, after) { return }
        if (before + after).contains(followed.inserted) {
            if followed.then == nil { self.followed?.then = (before, after) }
            return
        }
        // A dictation, or the time to take one back, is not interrupted. The next change comes here again.
        guard let then = followed.then, state == .rest else { return }
        followed.last = (before, after)
        self.followed = followed
        let known = parts.vocabulary.load()
        let edit = FieldEdit(
            vocabulary: known, inserted: followed.inserted, before: then.before, after: then.after,
            beforeNow: before, afterNow: after)
        guard let term = learnFromField(edit: edit) else { return }
        let learned = LearnedName(term: term, before: known.first { $0.id == term.id })
        guard (try? parts.vocabulary.put(term)) != nil else { return }
        self.followed = nil
        show(.learned(learned))
    }

    func forget(_ learned: LearnedName) {
        // Changed in the app since: then it is the user's own.
        if parts.vocabulary.load().contains(learned.term) {
            try? learned.before.map(parts.vocabulary.put) ?? parts.vocabulary.remove(learned.term.id)
        }
        endStepBack()
    }
}
