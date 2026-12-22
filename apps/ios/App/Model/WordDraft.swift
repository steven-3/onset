import Foundation
import OnsetText

/// The text of a dictation while the user corrects a word in it.
struct FixDraft: Identifiable, Equatable {
    let dictation: Dictation
    var text: String
    var id: Dictation.ID { dictation.id }

    init(_ dictation: Dictation) { (self.dictation, text) = (dictation, dictation.text) }
}

/// A word while it is being edited.
struct WordDraft: Identifiable, Equatable {
    struct Mishearing: Identifiable, Equatable {
        let id = UUID()
        var text: String
    }

    let id: String
    let isNew: Bool
    var term: String
    var mishearings: [Mishearing]

    init() {
        (id, isNew, term, mishearings) = (UUID().uuidString, true, "", [Mishearing(text: "")])
    }

    init(_ term: Term) {
        (id, isNew, self.term) = (term.id, false, term.term)
        mishearings = (term.heardAs.isEmpty ? [""] : term.heardAs).map(Mishearing.init)
    }

    var canSave: Bool { !Self.trimmed(term).isEmpty }

    /// Without blanks, repeats, and mishearings that are the word itself.
    var saved: Term {
        let word = Self.trimmed(term)
        var heard: [String] = []
        for phrase in mishearings.map({ Self.trimmed($0.text) }) where !phrase.isEmpty && phrase != word {
            if !heard.contains(where: { $0.caseInsensitiveCompare(phrase) == .orderedSame }) { heard.append(phrase) }
        }
        return Term(id: id, term: word, heardAs: heard)
    }

    private static func trimmed(_ text: String) -> String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
}
