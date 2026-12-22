import Foundation
import Observation

/// Every setting, read from where the keyboard reads and writes it too. Nothing is kept here, so
/// the screens can not show a value the keyboard has already changed.
@Observable
final class AppSettings {
    /// The size the keyboard opens in.
    enum OpeningSize: String, CaseIterable { case last, compact, full }

    /// What the last setup step lets the user try. The keyboard adds each to `keyboard_practice`
    /// when it happens.
    enum Practice: String, CaseIterable { case dictate, hold, cancel, undo }

    static let keepChoices: [Int?] = [7, 30, 90, 365, nil]
    static let readyChoices = [0, 5, 15, 60]

    @ObservationIgnored private let store: UserDefaults
    @ObservationIgnored private let preferences: Preferences
    private var revision = 0

    init(_ store: UserDefaults = AppGroup.defaults) {
        (self.store, preferences) = (store, Preferences(store))
    }

    /// Looks again at what the keyboard may have written.
    func refresh() { revision += 1 }

    var mode: String {
        get { read { preferences.mode } }
        set { write { preferences.mode = newValue } }
    }
    var language: Locale {
        get { read { preferences.language } }
        set { write { preferences.language = newValue } }
    }
    var smartFormatting: Bool {
        get { read { preferences.smartFormatting } }
        set { write { preferences.smartFormatting = newValue } }
    }
    var saveHistory: Bool {
        get { read { preferences.saveHistory } }
        set { write { preferences.saveHistory = newValue } }
    }
    var liveWordsInField: Bool {
        get { read { preferences.liveWordsInField } }
        set { write { preferences.liveWordsInField = newValue } }
    }
    var haptics: Bool {
        get { read { preferences.haptics } }
        set { write { preferences.haptics = newValue } }
    }
    var finishedSetup: Bool {
        get { read { preferences.finishedSetup } }
        set { write { preferences.finishedSetup = newValue } }
    }
    /// Nothing means forever.
    var keepDays: Int? {
        get { read { store.integer(forKey: "history_keep_days") }.nonZero }
        set { write { store.set(newValue ?? 0, forKey: "history_keep_days") } }
    }
    var openingSize: OpeningSize {
        get { read { store.string(forKey: "keyboard_opens_as").flatMap(OpeningSize.init) } ?? .last }
        set { write { store.set(newValue.rawValue, forKey: "keyboard_opens_as") } }
    }
    var keyClicks: Bool {
        get { read { flag("key_clicks") } }
        set { write { store.set(newValue, forKey: "key_clicks") } }
    }
    var swipeToType: Bool {
        get { read { flag("swipe_to_type") } }
        set { write { store.set(newValue, forKey: "swipe_to_type") } }
    }
    /// How long the microphone stays ready for the keyboard after the app was open. 0 is off.
    var readyMinutes: Int {
        get { read { store.object(forKey: "stay_ready_minutes") as? Int } ?? 5 }
        set { write { store.set(newValue, forKey: "stay_ready_minutes") } }
    }
    var rewritesWithApple: Bool {
        get { read { flag("rewrite_with_apple_intelligence") } }
        set { write { store.set(newValue, forKey: "rewrite_with_apple_intelligence") } }
    }

    // MARK: What the keyboard tells the app

    /// When the keyboard last ran with Full Access. iOS gives an app no other way to know.
    var keyboardSeen: Date? { read { store.object(forKey: "keyboard_seen_with_full_access") as? Date } }

    var practiced: Set<Practice> {
        read { Set((store.stringArray(forKey: "keyboard_practice") ?? []).compactMap(Practice.init)) }
    }
    func forgetPractice() { write { store.removeObject(forKey: "keyboard_practice") } }

    // MARK: Setup

    /// iOS ends the app when the user changes its microphone switch in Settings. Setup goes on
    /// where it was.
    var setupStep: Int {
        get { read { store.integer(forKey: "setup_step") } }
        set { write { store.set(newValue, forKey: "setup_step") } }
    }

    private func read<T>(_ value: () -> T) -> T {
        _ = revision
        return value()
    }
    private func write(_ change: () -> Void) {
        change()
        revision += 1
    }
    /// On until the user turns it off.
    private func flag(_ key: String) -> Bool { store.object(forKey: key) as? Bool ?? true }
}

private extension Int {
    var nonZero: Int? { self == 0 ? nil : self }
}
