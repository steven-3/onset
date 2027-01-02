import Foundation

/// How the user sounds, as numbers from which no word and no sound can be made again, one set from
/// each of the last dictations in which nobody else talked. A keyboard lives too briefly to learn
/// it every time, so it is in a file the app and its keyboard share, while "Write only my voice" is
/// on. It is in no backup and goes nowhere.
struct Voiceprints {
    /// From so many dictations on the user is known.
    nonisolated static let enough = 2
    private static let most = 6

    let file: URL
    init(file: URL = AppGroup.folder.appending(path: "own-voice.json")) { self.file = file }

    func load() -> [[Float]] {
        (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([[Float]].self, from: $0) } ?? []
    }

    func add(_ voice: [Float]) {
        guard let data = try? JSONEncoder().encode((load() + [voice]).suffix(Self.most)),
              (try? data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])) != nil
        else { return }
        var (file, rules) = (file, URLResourceValues())
        rules.isExcludedFromBackup = true
        // One that would be in a backup is not kept.
        do { try file.setResourceValues(rules) } catch { forget() }
    }

    func forget() { try? FileManager.default.removeItem(at: file) }
}
