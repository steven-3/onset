import AppIntents

/// Makes Dictate appear in Shortcuts, Spotlight, Siri and the Action Button’s settings without any
/// setup.
nonisolated struct OnsetShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: DictateIntent(),
            phrases: [
                "Dictate with \(.applicationName)",
                "Start \(.applicationName)",
                "Talk to \(.applicationName)",
                "Stop \(.applicationName)",
            ],
            shortTitle: "Dictate", systemImageName: "mic.fill")
        AppShortcut(
            intent: NewNoteIntent(),
            phrases: ["New \(.applicationName) note", "New note with \(.applicationName)"],
            shortTitle: "New note", systemImageName: "note.text")
    }
}
