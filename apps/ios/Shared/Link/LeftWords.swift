import Foundation

/// Words of a keyboard that is gone, for Insert last of the next one.
struct LeftWords {
    let id: UUID
    let text: String
    /// `LinkClock` time.
    let at: Double
    /// They are in a field now, so nobody has to keep them.
    let settle: () -> Void
}

/// The words of the newest dictation while History is off: iOS may end a keyboard at any moment,
/// and then the next one offers them. One file, gone once the words are in a field, or after a minute.
struct Drafts {
    var folder = LinkFolder.shared
    var kept = LinkTiming().resultFresh

    private struct Draft: Codable {
        let id: UUID
        let text: String
        let at: Double
    }

    /// Returns what deletes the file when its time is up, to be cancelled by the next save.
    func save(_ text: String, id: UUID) -> Task<Void, Never> {
        try? folder.write(Draft(id: id, text: text, at: LinkClock.now), to: .draft)
        return Task {
            try? await Task.sleep(for: .seconds(kept))
            if !Task.isCancelled { remove(id) }
        }
    }

    var newest: LeftWords? {
        guard let draft = folder.read(Draft.self, from: .draft), LinkClock.age(of: draft.at) < kept else { return nil }
        return LeftWords(id: draft.id, text: draft.text, at: draft.at) { remove(draft.id) }
    }

    /// The file may be another keyboard's by now.
    func remove(_ id: UUID) {
        if folder.read(Draft.self, from: .draft)?.id == id { folder.remove(.draft) }
    }

    /// For the file of a keyboard that iOS stopped before the time was up.
    func dropOld() {
        if newest == nil { folder.remove(.draft) }
    }
}
