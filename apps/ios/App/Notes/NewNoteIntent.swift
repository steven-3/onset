import AppIntents

/// Opens Onset and listens: what the user says is a new note.
nonisolated struct NewNoteIntent: AppIntent {
    static let title: LocalizedStringResource = "New note"
    static let description = IntentDescription("Opens Onset and writes what you say into a new note.")
    static var supportedModes: IntentModes { .foreground(.immediate) }

    /// The app fills this in when it starts.
    @MainActor static var start: (() -> Void)?

    @MainActor func perform() async throws -> some IntentResult {
        Self.start?()
        return .result()
    }
}
