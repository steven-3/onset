import Foundation

enum KeyboardSize: String, CaseIterable, Sendable {
    /// The talk bar and a few keys.
    case compact
    /// The talk bar above every key.
    case full
}

/// What setup lets the user try in the keyboard.
enum Practice: String, CaseIterable, Sendable { case dictate, hold, cancel, undo }

/// What the user chose. The app writes it, the keyboard reads it and changes the two things its
/// own menu offers.
struct Preferences {
    private let store: UserDefaults
    init(_ store: UserDefaults = AppGroup.defaults) { self.store = store }

    var mode: String {
        get { store.string(forKey: "mode") ?? "casual" }
        nonmutating set { store.set(newValue, forKey: "mode") }
    }
    /// Nothing: the size it had last.
    var keyboardOpensAs: KeyboardSize? {
        get { store.string(forKey: "keyboard_opens_as").flatMap(KeyboardSize.init) }
        nonmutating set { store.set(newValue?.rawValue ?? "last", forKey: "keyboard_opens_as") }
    }
    /// The phone's first language until one is chosen. `Locale.current` would be English, the only
    /// language the app itself comes in.
    var language: Locale {
        get { (store.string(forKey: "language") ?? Locale.preferredLanguages.first).map(Locale.init(identifier:)) ?? .current }
        nonmutating set { store.set(newValue.identifier(.bcp47), forKey: "language") }
    }
    var hasLanguage: Bool { store.string(forKey: "language") != nil }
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
    var keyClicks: Bool {
        get { flag("key_clicks") }
        nonmutating set { store.set(newValue, forKey: "key_clicks") }
    }
    /// How strong a key feels, as set beside Apple’s keyboard.
    var tapStrength: Float {
        get { (store.object(forKey: "tap_strength") as? NSNumber)?.floatValue ?? KeyFeel.strength }
        nonmutating set { store.set(newValue, forKey: "tap_strength") }
    }
    /// How loud a key clicks, set the same way.
    var clickLevel: Int {
        get { (store.object(forKey: "click_level") as? NSNumber)?.intValue ?? KeyFeel.clickLevel }
        nonmutating set { store.set(newValue, forKey: "click_level") }
    }
    /// Space and marks correct the word before them. Off: it stays as typed.
    var autoCorrection: Bool {
        get { flag("auto_correction") }
        nonmutating set { store.set(newValue, forKey: "auto_correction") }
    }
    /// Shift turns itself on where a field wants a capital.
    var autoCapitalization: Bool {
        get { flag("auto_capitalization") }
        nonmutating set { store.set(newValue, forKey: "auto_capitalization") }
    }
    var swipeToType: Bool {
        get { flag("swipe_to_type") }
        nonmutating set { store.set(newValue, forKey: "swipe_to_type") }
    }
    /// A name the user puts right in the text field goes into the vocabulary.
    var learnFromEdits: Bool {
        get { flag("learn_from_edits") }
        nonmutating set { store.set(newValue, forKey: "learn_from_edits") }
    }
    /// Apple Intelligence improves the modes that rewrite.
    var rewritesWithApple: Bool {
        get { flag("rewrite_with_apple_intelligence") }
        nonmutating set { store.set(newValue, forKey: "rewrite_with_apple_intelligence") }
    }
    /// Leaves out what other people say. Off until the user turns it on, because it keeps how they sound.
    var ownVoice: Bool {
        get { store.bool(forKey: "own_voice") }
        nonmutating set { store.set(newValue, forKey: "own_voice") }
    }
    /// How long the app keeps the microphone ready for the keyboard after a dictation. 0 is off.
    var readyMinutes: Int {
        get { store.object(forKey: "stay_ready_minutes") as? Int ?? 5 }
        nonmutating set { store.set(newValue, forKey: "stay_ready_minutes") }
    }

    // MARK: What the keyboard tells the app

    /// When the keyboard last ran with Full Access. iOS gives an app no other way to know.
    var keyboardSeen: Date? {
        get { store.object(forKey: "keyboard_seen_with_full_access") as? Date }
        nonmutating set { store.set(newValue, forKey: "keyboard_seen_with_full_access") }
    }
    /// What the user has tried in the keyboard, for the last step of setup.
    var practiced: Set<Practice> {
        get { Set((store.stringArray(forKey: "keyboard_practice") ?? []).compactMap(Practice.init)) }
        nonmutating set { store.set(newValue.map(\.rawValue).sorted(), forKey: "keyboard_practice") }
    }
    /// Written once each. The page that shows them forgets them when it opens.
    func note(_ practice: Practice) {
        if !practiced.contains(practice) { practiced.insert(practice) }
    }

    var finishedSetup: Bool {
        get { store.bool(forKey: "finished_setup") }
        nonmutating set { store.set(newValue, forKey: "finished_setup") }
    }

    /// On until the user turns it off.
    private func flag(_ key: String) -> Bool { store.object(forKey: key) as? Bool ?? true }
}
