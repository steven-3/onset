import Foundation

/// A note the user spoke or typed: their own document. It stays until they delete it, whatever
/// Settings say about History.
nonisolated struct Note: Identifiable, Equatable, Sendable {
    var id = UUID()
    var created = Date()
    var text: String

    var isBlank: Bool { text.allSatisfy(\.isWhitespace) }

    /// The first line with words.
    var title: String { lines.first ?? "Empty note" }
    /// What follows the title, in one line.
    var rest: String { lines.dropFirst().joined(separator: " ") }

    private var lines: [String] {
        text.split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }
}

nonisolated extension Note: Codable {
    /// Goes up when a file can no longer be read the old way. A file from a newer app is not
    /// opened, so that saving it does not drop what this app does not know.
    static let version = 1

    private enum Key: String, CodingKey { case version, id, created, text }

    init(from decoder: any Decoder) throws {
        let file = try decoder.container(keyedBy: Key.self)
        guard try file.decode(Int.self, forKey: .version) <= Self.version else {
            throw DecodingError.dataCorruptedError(forKey: .version, in: file, debugDescription: "from a newer Onset")
        }
        id = try file.decode(UUID.self, forKey: .id)
        created = try file.decode(Date.self, forKey: .created)
        text = try file.decode(String.self, forKey: .text)
    }

    func encode(to encoder: any Encoder) throws {
        var file = encoder.container(keyedBy: Key.self)
        try file.encode(Self.version, forKey: .version)
        try file.encode(id, forKey: .id)
        try file.encode(created, forKey: .created)
        try file.encode(text, forKey: .text)
    }
}

/// The notes of one day, under its heading.
struct NoteDay: Identifiable, Equatable {
    let id: Date
    let title: String
    let notes: [Note]

    /// Newest day first. An empty note is one the user is in, or has just left.
    static func group(
        _ notes: [Note], matching query: String = "", now: Date = Date(), calendar: Calendar = .current
    ) -> [NoteDay] {
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let found = notes.filter { !$0.isBlank && (query.isEmpty || $0.text.localizedStandardContains(query)) }
        return Dictionary(grouping: found) { calendar.startOfDay(for: $0.created) }
            .sorted { $0.key > $1.key }
            .map { NoteDay(id: $0.key, title: HistoryDay.title($0.key, now: now, calendar: calendar), notes: $0.value) }
    }
}
