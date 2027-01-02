import Foundation
import OnsetText

/// The words the user taught Onset. The app writes them, and the keyboard one that was put right in a
/// text field.
struct Vocabulary {
    private struct Saved: Codable {
        var id: String
        var term: String
        var heardAs: [String]
    }

    let file: URL
    init(file: URL = AppGroup.folder.appending(path: "vocabulary.json")) { self.file = file }

    func load() -> [Term] { (try? read()) ?? [] }

    private func read() throws -> [Term] {
        guard FileManager.default.fileExists(atPath: file.path) else { return [] }
        return try JSONDecoder().decode([Saved].self, from: Data(contentsOf: file))
            .map { Term(id: $0.id, term: $0.term, heardAs: $0.heardAs) }
    }

    /// Adds the word, or replaces the one with the same id. Nothing is written over a file that cannot be read.
    func put(_ term: Term) throws {
        var terms = try read()
        if let at = terms.firstIndex(where: { $0.id == term.id }) { terms[at] = term } else { terms.append(term) }
        try save(terms)
    }
    func remove(_ id: String) throws { try save(read().filter { $0.id != id }) }

    func save(_ terms: [Term]) throws {
        let saved = terms.map { Saved(id: $0.id, term: $0.term, heardAs: $0.heardAs) }
        try JSONEncoder().encode(saved).write(
            to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }
}
