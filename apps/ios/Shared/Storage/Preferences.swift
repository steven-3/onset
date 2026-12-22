import Foundation

enum KeyboardSize: String, CaseIterable, Sendable {
    /// The talk bar and a few keys.
    case compact
    /// The talk bar above every key.
    case full
}

/// What the user chose. The app writes it, the keyboard reads it and changes the two things its
/// own menu offers.
struct Preferences {
    private let store: UserDefaults
    init(_ store: UserDefaults = AppGroup.defaults) { self.store = store }

    var mode: String {
        get { store.string(forKey: "mode") ?? "casual" }
        nonmutating set { store.set(newValue, forKey: "mode") }
    }
    var keyboardSize: KeyboardSize {
        get { store.string(forKey: "keyboard_size").flatMap(KeyboardSize.init) ?? .compact }
        nonmutating set { store.set(newValue.rawValue, forKey: "keyboard_size") }
    }
    var language: Locale {
        get { store.string(forKey: "language").map(Locale.init(identifier:)) ?? .current }
        nonmutating set { store.set(newValue.identifier(.bcp47), forKey: "language") }
    }
    var smartFormatting: Bool {
        get { flag("smart_formatting") }
        nonmutating set { store.set(newValue, forKey: "smart_formatting") }
    }
    /// Words appear in the text field while the user talks. Off: they show in the bar.
    var liveWordsInField: Bool {
        get { flag("live_words_in_field") }
        nonmutating set { store.set(newValue, forKey: "live_words_in_field") }
    }
    var saveHistory: Bool {
        get { flag("save_history") }
        nonmutating set { store.set(newValue, forKey: "save_history") }
    }
    var haptics: Bool {
        get { flag("haptics") }
        nonmutating set { store.set(newValue, forKey: "haptics") }
    }
    var finishedSetup: Bool {
        get { store.bool(forKey: "finished_setup") }
        nonmutating set { store.set(newValue, forKey: "finished_setup") }
    }

    /// On until the user turns it off.
    private func flag(_ key: String) -> Bool { store.object(forKey: key) as? Bool ?? true }
}
