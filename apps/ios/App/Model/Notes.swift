import Foundation
import Observation

/// The notes, one file each, like History. Only the app opens them, so they are in its own
/// container and not in the folder it shares with the keyboard.
@Observable
final class Notes {
    /// Newest first.
    private(set) var all: [Note] = []
    /// False until the folder was read once, so an empty screen never flashes up.
    private(set) var isLoaded = false

    @ObservationIgnored let folder: URL
    /// Counts what was changed here. A look at the folder that started before is out of date.
    @ObservationIgnored private var changes = 0

    init(folder: URL = .applicationSupportDirectory.appending(path: "Notes")) { self.folder = folder }

    subscript(id: UUID) -> Note? { all.first { $0.id == id } }

    /// A file that cannot be read is skipped and left where it is.
    func load() async {
        while !Task.isCancelled {
            let before = changes
            let look = await HistoryReader.look(in: folder, known: [:])
            guard before == changes else { continue }
            show(look.fresh.compactMap { try? JSONDecoder().decode(Note.self, from: $0.data) })
            isLoaded = true
            return
        }
    }

    /// Adds the note, or replaces the one with the same id. It may be written while the iPhone is
    /// locked: the user goes on talking.
    func save(_ note: Note) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try JSONEncoder().encode(note).write(
            to: url(note.id), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        changes += 1
        show(all.filter { $0.id != note.id } + [note])
    }

    func delete(_ id: UUID) throws {
        try FileManager.default.removeItem(at: url(id))
        changes += 1
        show(all.filter { $0.id != id })
    }

    private func show(_ notes: [Note]) {
        let newest = notes.sorted { $0.created > $1.created }
        if newest != all { all = newest }
    }

    private func url(_ id: UUID) -> URL { folder.appending(path: "\(id.uuidString).json") }
}
