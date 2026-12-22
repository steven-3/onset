import Foundation

/// A dictation in History.
struct Dictation: Codable, Identifiable, Equatable, Sendable {
    enum Origin: String, Codable, Sendable { case keyboard, app, shortcut }

    var id = UUID()
    var date = Date()
    var heard: String
    var text: String
    var mode: String
    var seconds: Double
    var origin: Origin
    /// The text reached the field or the clipboard.
    var delivered: Bool
}

/// History, one file per dictation. The app and the keyboard are two processes that iOS may
/// suspend at any moment, so nothing is shared that would need a lock: a file appears complete or
/// not at all, and nobody rewrites another's.
struct Dictations {
    let folder: URL
    init(folder: URL = AppGroup.folder.appending(path: "History")) { self.folder = folder }

    func save(_ dictation: Dictation) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try JSONEncoder().encode(dictation).write(
            to: url(dictation.id), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    /// Newest first. A file that cannot be read is skipped and left where it is.
    func all() -> [Dictation] {
        let files = (try? FileManager.default.contentsOfDirectory(
            at: folder, includingPropertiesForKeys: nil)) ?? []
        return files.filter { $0.pathExtension == "json" }
            .compactMap { try? JSONDecoder().decode(Dictation.self, from: Data(contentsOf: $0)) }
            .sorted { $0.date > $1.date }
    }

    func delete(_ id: UUID) throws { try FileManager.default.removeItem(at: url(id)) }

    func deleteAll() throws {
        for dictation in all() { try delete(dictation.id) }
    }

    private func url(_ id: UUID) -> URL { folder.appending(path: "\(id.uuidString).json") }
}
