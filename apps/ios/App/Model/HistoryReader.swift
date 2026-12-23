import Foundation

/// Reads the History folder without holding up the screen. Only files that are new or changed since
/// the last look are opened, so coming back to the app costs one directory listing.
nonisolated enum HistoryReader {
    struct File: Sendable {
        let name: String
        let changed: Date
        let data: Data
    }

    struct Look: Sendable {
        var names: Set<String> = []
        var fresh: [File] = []
    }

    @concurrent static func look(in folder: URL, known: [String: Date]) async -> Look {
        let files = (try? FileManager.default.contentsOfDirectory(
            at: folder, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        var look = Look()
        for file in files where file.pathExtension == "json" {
            let name = file.lastPathComponent
            look.names.insert(name)
            let changed = (try? file.resourceValues(forKeys: [.contentModificationDateKey]))?
                .contentModificationDate ?? .distantPast
            guard known[name] != changed, let data = try? Data(contentsOf: file) else { continue }
            look.fresh.append(File(name: name, changed: changed, data: data))
        }
        return look
    }
}
