import Foundation

/// How the user sounds, as numbers from which no word and no sound can be made again, one set from
/// each of the last dictations in which nobody else talked. A keyboard lives too briefly to learn
/// it every time, so it is in a file the app and its keyboard share, while "Write only my voice" is
/// on. It is in no backup and goes nowhere.
struct Voiceprints {
    /// From so many dictations on the user is known.
    nonisolated static let enough = 2
    private static let most = 6
    /// As alike as `VoiceListener` wants the loudest voice to be.
    private static let alike: Float = 0.35

    let file: URL
    init(file: URL = AppGroup.folder.appending(path: "own-voice.json")) { self.file = file }

    func load() -> [[Float]] {
        (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([[Float]].self, from: $0) } ?? []
    }

    /// A television that talks alone is one voice too. So the first two have to be alike, or the older
    /// one goes, and from then on only a voice like a known one is taken.
    func add(_ voice: [Float]) {
        let known = load()
        let isAlike = known.contains { SpeakerModel.likeness($0, voice) >= Self.alike }
        guard isAlike || known.count < Self.enough else { return }
        let kept = isAlike ? known : []
        guard let data = try? JSONEncoder().encode((kept + [voice]).suffix(Self.most)),
              (try? data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])) != nil
        else { return }
        var (file, rules) = (file, URLResourceValues())
        rules.isExcludedFromBackup = true
        // One that would be in a backup is not kept.
        do { try file.setResourceValues(rules) } catch { forget() }
    }

    func forget() { try? FileManager.default.removeItem(at: file) }
}
