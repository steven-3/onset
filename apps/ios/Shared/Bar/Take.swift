import Foundation

/// One dictation, from the touch on Dictate until its words are where they belong. It knows what
/// was said, what of it is in the field, and keeps History up to date.
final class Take {
    enum Ending: Equatable {
        case stopped
        /// The user would rather have the words as they were said.
        case kept
        /// A key was pressed. The words stay where they are.
        case typedOver
        /// The keyboard went away.
        case hidden
        /// The message was sent with our words in it.
        case sent
    }

    let session: any Dictating
    var fieldID: UUID?
    /// Our words in the field.
    var live: LiveField
    /// The words so far.
    private(set) var words = ""
    /// Every word, once the dictation is over.
    var heard: String?
    /// The words to insert.
    var text: String?
    var ending: Ending?
    var wasHeld = false
    var wasInterrupted = false
    /// The words that our text in the field, or in the message that was sent, stands for.
    var wordsInField = ""
    /// The keyboard that shows it. Another one than began it, when iOS made a new keyboard meanwhile.
    weak var bar: BarModel?
    /// The final text went where the ending says.
    var isPlaced = false
    /// The field has shown our words. Empty after that, somebody took them out.
    private(set) var wasSeen = false

    /// Spoken into a password or the like. No file and no other field gets these words.
    let isPrivate: Bool
    private let history: Dictations?
    /// Where the words wait while History is off.
    private let drafts: Drafts?
    private var draftEnds: Task<Void, Never>?
    private var entry: Dictation
    private var savedAt: TimeInterval?

    init(
        session: any Dictating, field: any HostField, allowsLive: Bool, history: Dictations?, drafts: Drafts? = nil
    ) {
        self.session = session
        isPrivate = field.isPrivate
        self.history = isPrivate ? nil : history
        self.drafts = isPrivate ? nil : drafts
        fieldID = field.fieldID
        live = LiveField(field: field, allowsLive: allowsLive && field.takesLiveWords)
        entry = Dictation(heard: "", text: "", mode: "", seconds: 0, origin: .keyboard, delivered: false)
    }

    /// The recognizer may take a word back. It does not take back everything.
    func hear(_ text: String) {
        if !text.isEmpty { words = text }
    }

    func save(text: String, mode: String) {
        entry.heard = heard ?? words
        entry.text = text
        entry.mode = mode
        entry.seconds = session.seconds > 0 ? session.seconds : entry.seconds
        store()
    }

    private func store() {
        try? history?.save(entry)
        draftEnds?.cancel()
        if entry.delivered { drafts?.remove(entry.id) } else { draftEnds = drafts?.save(entry.text, id: entry.id) }
    }

    /// While the user talks: iOS may end a keyboard at any moment, and then this is what remains.
    /// Returns when to come again, if it is too soon for these words.
    func saveDraft(mode: String, at now: TimeInterval) -> TimeInterval? {
        if let savedAt, now < savedAt + 2 { return savedAt + 2 }
        savedAt = now
        save(text: words, mode: mode)
        return nil
    }

    var id: UUID { entry.id }
    var isDelivered: Bool { entry.delivered }

    func markDelivered(_ isDelivered: Bool = true) {
        guard isDelivered != entry.delivered else { return }
        entry.delivered = isDelivered
        store()
    }

    /// Whether the field shows our words right before the cursor, as far as it shows anything.
    func isShown(in field: any HostField) -> Bool {
        let (ours, shown) = (Self.plain(live.typed), Self.plain(field.textBeforeCursor ?? ""))
        guard field.fieldID == fieldID, !ours.isEmpty, !shown.isEmpty else { return false }
        return shown.hasSuffix(ours) || ours.hasSuffix(shown)
    }

    /// Whether no word came after the text that is in the field. Capitals and marks are no words.
    var isAllInField: Bool {
        func letters(_ text: String) -> String { text.lowercased().filter { $0.isLetter || $0.isNumber } }
        return !live.isCut && letters(wordsInField) == letters(heard ?? words)
    }

    func mayGo(into field: any HostField) -> Bool {
        // The proxy can have no identifier at all between fields.
        !isPrivate || (fieldID != nil && field.isPrivate && field.fieldID == fieldID)
    }

    func look(at field: any HostField) {
        if isShown(in: field) { wasSeen = true }
    }

    /// Whether live words can go into the field, and be corrected there.
    func canWriteLive(in field: any HostField) -> Bool {
        live.writesLive && !words.contains(where: \.isDeletedInPieces)
            // The first word would replace what the user has selected since.
            && !(live.typed.isEmpty && !(field.selectedText ?? "").isEmpty)
    }

    /// Nothing of ours is in the field yet, so the text goes where the cursor is by now.
    func refresh(in field: any HostField) {
        guard live.typed.isEmpty, field.fieldID == fieldID else { return }
        live = LiveField(field: field, allowsLive: true)
    }

    /// Our words were in the field, and now nothing is: the message was sent. While they are being
    /// taken out, an empty field says nothing.
    func wasSent(from field: any HostField) -> Bool {
        wasSeen && field.fieldID == fieldID && !live.typed.isEmpty && !live.isCut
            && (field.textBeforeCursor ?? "").isEmpty && (field.textAfterCursor ?? "").isEmpty
            && (field.selectedText ?? "").isEmpty
    }

    private static func plain(_ text: String) -> String {
        String(text.map { "‘’".contains($0) ? "'" : "“”".contains($0) ? "\"" : $0 })
    }
}

/// Words that a new keyboard in the same process offers again. Any later one finds them in History,
/// or for a minute in `Drafts`.
final class Leftovers {
    static let shared = Leftovers()
    /// Its keyboard went away before the words were delivered. For the field they were spoken into.
    var take: Take? { didSet { if let take { unplaced = take } } }
    /// For any field, under Insert last.
    var unplaced: Take?
}

extension Dictations {
    /// The last one, without reading the others: History may be long and a keyboard is small.
    func newest() -> Dictation? {
        let files = (try? FileManager.default.contentsOfDirectory(
            at: folder, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        let dated = files.filter { $0.pathExtension == "json" }.compactMap { file in
            (try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate)
                .map { (file, $0) }
        }
        return dated.max { $0.1 < $1.1 }.flatMap {
            try? JSONDecoder().decode(Dictation.self, from: Data(contentsOf: $0.0))
        }
    }
}
