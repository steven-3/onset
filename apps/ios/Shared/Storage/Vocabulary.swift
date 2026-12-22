import Foundation
import OnsetText

/// The words the user taught Onset. Written by the app only.
struct Vocabulary {
    private struct Saved: Codable {
        var id: String
        var term: String
        var heardAs: [String]
    }

    let file: URL
    init(file: URL = AppGroup.folder.appending(path: "vocabulary.json")) { self.file = file }

    func load() -> [Term] {
        guard let data = try? Data(contentsOf: file),
              let saved = try? JSONDecoder().decode([Saved].self, from: data) else { return [] }
        return saved.map { Term(id: $0.id, term: $0.term, heardAs: $0.heardAs) }
    }

    func save(_ terms: [Term]) throws {
        let saved = terms.map { Saved(id: $0.id, term: $0.term, heardAs: $0.heardAs) }
        try JSONEncoder().encode(saved).write(
            to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }
}
