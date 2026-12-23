import Foundation

/// How Apple’s keyboard taps and clicks, as the files of this iPhone say it. Core Haptics looks the
/// patterns up by name in a list, and the list says which file has them.
nonisolated enum AppleKeys {
    static let tunings = URL(filePath: "/Library/Audio/Tunings")

    /// A line for each kind of key, or what stood in the way.
    static func read(_ tunings: URL = tunings) -> Result<String, any Error> {
        Result {
            // An iPhone may have a folder of its own beside the general one. Core Haptics takes that first.
            let folders = ((try? FileManager.default.contentsOfDirectory(at: tunings, includingPropertiesForKeys: nil)) ?? [])
                .filter { $0.lastPathComponent != "Generic" }.sorted { $0.path < $1.path } + [tunings.appending(path: "Generic")]
            let lists = folders.map { $0.appending(path: "Haptics/Library/hapticpatternlibrary.plist") }
            let list = lists.first { FileManager.default.fileExists(atPath: $0.path) } ?? lists[lists.count - 1]
            let names = files(in: try PropertyListSerialization.propertyList(from: Data(contentsOf: list), format: nil))
            guard !names.isEmpty else { throw CocoaError(.fileReadCorruptFile) }
            return names.sorted { $0.key < $1.key }.map { name, path in
                do { return "\(name): \(try numbers(of: URL(filePath: path)))" } catch {
                    return "\(name): \(error.localizedDescription)"
                }
            }.joined(separator: "\n")
        }
    }

    /// The names of the keyboard and their files, wherever in the list they stand.
    private static func files(in list: Any) -> [String: String] {
        guard let list = list as? [String: Any] else { return [:] }
        var found: [String: String] = [:]
        for (name, value) in list {
            if let path = value as? String {
                if name.hasPrefix("Keyboard") { found[name] = path }
            } else {
                found.merge(files(in: value)) { first, _ in first }
            }
        }
        return found
    }

    static func numbers(of pattern: URL) throws -> String {
        let data = try Data(contentsOf: pattern)
        let read = try (try? JSONSerialization.jsonObject(with: data))
            ?? PropertyListSerialization.propertyList(from: data, format: nil)
        guard let root = read as? [String: Any], let parts = root["Pattern"] as? [[String: Any]] else {
            throw CocoaError(.fileReadCorruptFile)
        }
        var said = parts.compactMap { $0["Event"] as? [String: Any] }.map { event in
            var words = [event["EventType"] as? String ?? "Event"]
            if let file = event["EventWaveformPath"] as? String { words.append((file as NSString).lastPathComponent) }
            for (key, name) in [("Time", "at"), ("EventDuration", "for")] {
                if let time = event[key] as? Double, time > 0 { words.append("\(name) \(time) s") }
            }
            for parameter in event["EventParameters"] as? [[String: Any]] ?? [] {
                guard let name = parameter["ParameterID"] as? String, let value = parameter["ParameterValue"] as? Double else { continue }
                words.append("\(name) \(value.formatted(.number.precision(.fractionLength(0...4)).locale(.init(identifier: "en_US"))))")
            }
            return words.joined(separator: " ")
        }
        if let setup = root["Configuration"] as? [String: Any], !setup.isEmpty {
            said.append(setup.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: " "))
        }
        return said.joined(separator: "; ")
    }
}
