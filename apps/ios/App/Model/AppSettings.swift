import Foundation
import Observation

/// Every setting, read from where the keyboard reads and writes it too. Nothing is kept here, so
/// the screens can not show a value the keyboard has already changed.
@Observable
final class AppSettings {
    /// The size the keyboard opens in.
    enum OpeningSize: String, CaseIterable { case last, compact, full }

    static let keepChoices: [Int?] = [7, 30, 90, 365, nil]
    static let readyChoices = [0, 5, 15, 60]

    @ObservationIgnored private let store: UserDefaults
    @ObservationIgnored private let preferences: Preferences
    /// The keyboards that are turned on in Settings, if iOS says.
    @ObservationIgnored private let keyboards: () -> [String]?
    @ObservationIgnored private let voiceprints: Voiceprints
    private var revision = 0
    /// The microphone may be open for the time that was chosen before.
    @ObservationIgnored var onReadyTimeChange: () -> Void = {}

    init(
        _ store: UserDefaults = AppGroup.defaults, voiceprints: Voiceprints = Voiceprints(),
        keyboards: @escaping () -> [String]? = { UserDefaults.standard.stringArray(forKey: "AppleKeyboards") }
    ) {
        (self.store, preferences, self.keyboards) = (store, Preferences(store), keyboards)
        self.voiceprints = voiceprints
        // A keyboard that was learning while it was turned off may have left one.
        if !preferences.ownVoice { voiceprints.forget() } else {
            // Again after an update of iOS.
            Task.detached(priority: .utility) { _ = SpeakerModel.bundled() }
        }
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
    var hasLanguage: Bool { read { preferences.hasLanguage } }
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
    var learnFromEdits: Bool {
        get { read { preferences.learnFromEdits } }
        set { write { preferences.learnFromEdits = newValue } }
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
        get { read { preferences.keyboardOpensAs }.flatMap { OpeningSize(rawValue: $0.rawValue) } ?? .last }
        set { write { preferences.keyboardOpensAs = KeyboardSize(rawValue: newValue.rawValue) } }
    }
    var keyClicks: Bool {
        get { read { preferences.keyClicks } }
        set { write { preferences.keyClicks = newValue } }
    }
    var tapStrength: Float {
        get { read { preferences.tapStrength } }
        set { write { preferences.tapStrength = newValue } }
    }
    var clickLevel: Double {
        get { read { Double(preferences.clickLevel) } }
        set { write { preferences.clickLevel = Int(newValue) } }
    }
    var autoCorrection: Bool {
        get { read { preferences.autoCorrection } }
        set { write { preferences.autoCorrection = newValue } }
    }
    var autoCapitalization: Bool {
        get { read { preferences.autoCapitalization } }
        set { write { preferences.autoCapitalization = newValue } }
    }
    var swipeToType: Bool {
        get { read { preferences.swipeToType } }
        set { write { preferences.swipeToType = newValue } }
    }
    /// How long the microphone stays ready for the keyboard after the app was open. 0 is off.
    var readyMinutes: Int {
        get { read { preferences.readyMinutes } }
        set {
            write { preferences.readyMinutes = newValue }
            onReadyTimeChange()
        }
    }
    var rewritesWithApple: Bool {
        get { read { preferences.rewritesWithApple } }
        set { write { preferences.rewritesWithApple = newValue } }
    }
    var ownVoice: Bool {
        get { read { preferences.ownVoice } }
        set {
            write { preferences.ownVoice = newValue }
            guard newValue else { return voiceprints.forget() }
            // Here, where there is memory for it, and not in the keyboard's first dictation.
            Task.detached(priority: .utility) { _ = SpeakerModel.bundled() }
        }
    }

    // MARK: What the keyboard tells the app

    static let keyboardID = (Bundle.main.bundleIdentifier ?? "") + ".keyboard"
    /// It ran with Full Access once, and was not turned off since.
    var isKeyboardOn: Bool {
        read { preferences.keyboardSeen != nil && keyboards()?.contains(Self.keyboardID) != false }
    }
    var practiced: Set<Practice> { read { preferences.practiced } }
    func forgetPractice() { write { preferences.practiced = [] } }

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
}

private extension Int {
    var nonZero: Int? { self == 0 ? nil : self }
}
