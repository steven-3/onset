import Foundation
import Observation
import OnsetText

/// History and Vocabulary as the screens show them. The keyboard writes History too, so the folder
/// is looked at again whenever the app comes to the front.
@Observable
final class Library {
    /// Newest first.
    private(set) var dictations: [Dictation] = []
    private(set) var terms: [Term] = []
    /// False until the folder was read once, so an empty screen never flashes up.
    private(set) var isLoaded = false
    let notes: Notes

    @ObservationIgnored private let history: Dictations
    @ObservationIgnored private let vocabulary: Vocabulary
    @ObservationIgnored private let drafts: Drafts
    @ObservationIgnored private var read: [String: (changed: Date, dictation: Dictation)] = [:]
    /// Counts what the user changed here. A look at the folder that started before is out of date.
    @ObservationIgnored private var changes = 0

    init(
        history: Dictations = Dictations(), vocabulary: Vocabulary = Vocabulary(), notes: Notes = Notes(),
        drafts: Drafts = Drafts()
    ) {
        (self.history, self.vocabulary, self.notes, self.drafts) = (history, vocabulary, notes, drafts)
        terms = Self.sorted(vocabulary.load())
    }

    // MARK: History

    /// Brings the screen up to date with the folder, and deletes what is older than `keepDays`, and
    /// the words of a keyboard that iOS stopped before it could delete them.
    func refresh(keepDays: Int?, now: Date = Date()) async {
        drafts.dropOld()
        // The keyboard may have learned a name.
        terms = Self.sorted(vocabulary.load())
        while !Task.isCancelled {
            let before = changes
            let look = await HistoryReader.look(in: history.folder, known: read.mapValues(\.changed))
            var fresh: [String: (Date, Dictation)] = [:]
            for (index, file) in look.fresh.enumerated() {
                if index % 100 == 99 { await Task.yield() }
                if let dictation = try? JSONDecoder().decode(Dictation.self, from: file.data) {
                    fresh[file.name] = (file.changed, dictation)
                }
            }
            guard before == changes else { continue }
            read = read.filter { look.names.contains($0.key) }.merging(fresh) { $1 }
            prune(keepDays: keepDays, now: now)
            show()
            isLoaded = true
            return
        }
    }

    /// How many dictations `keepDays` would delete.
    func count(olderThan keepDays: Int?, now: Date = Date()) -> Int {
        guard let limit = Self.limit(keepDays, now) else { return 0 }
        return dictations.count { $0.date < limit }
    }

    func save(_ dictation: Dictation) throws {
        try history.save(dictation)
        changes += 1
        read[Self.name(dictation.id)] = (.distantPast, dictation)
        show()
    }

    func delete(_ dictation: Dictation) throws {
        try history.delete(dictation.id)
        changes += 1
        read[Self.name(dictation.id)] = nil
        show()
    }

    private func prune(keepDays: Int?, now: Date) {
        guard let limit = Self.limit(keepDays, now) else { return }
        for (name, entry) in read where entry.dictation.date < limit {
            if (try? history.delete(entry.dictation.id)) != nil { read[name] = nil }
        }
    }

    private func show() {
        let newest = read.values.map(\.dictation).sorted { $0.date > $1.date }
        if newest != dictations { dictations = newest }
    }

    private static func limit(_ keepDays: Int?, _ now: Date) -> Date? {
        guard let keepDays, keepDays > 0 else { return nil }
        return Calendar.current.date(byAdding: .day, value: -keepDays, to: now)
    }

    private static func name(_ id: UUID) -> String { "\(id.uuidString).json" }

    // MARK: Vocabulary

    /// Adds the word, or replaces the one with the same id.
    func save(_ term: Term) throws {
        try write(terms.filter { $0.id != term.id } + [term])
    }

    func delete(_ term: Term) throws {
        try write(terms.filter { $0.id != term.id })
    }

    /// Remembers a word the user corrected. What was heard now means this word and no other.
    @discardableResult
    func learn(_ correction: Correction) throws -> Term {
        let isHeard = { (alias: String) in alias.caseInsensitiveCompare(correction.heard) == .orderedSame }
        var known = terms
        for index in known.indices { known[index].heardAs.removeAll(where: isHeard) }
        let index = known.firstIndex { $0.term == correction.term } ?? known.endIndex
        if index == known.endIndex {
            known.append(Term(id: UUID().uuidString, term: correction.term, heardAs: []))
        }
        known[index].heardAs.append(correction.heard)
        let learned = known[index]
        try write(known)
        return learned
    }

    private func write(_ changed: [Term]) throws {
        try vocabulary.save(changed)
        terms = Self.sorted(changed)
    }

    private static func sorted(_ terms: [Term]) -> [Term] {
        terms.sorted { $0.term.localizedStandardCompare($1.term) == .orderedAscending }
    }
}
