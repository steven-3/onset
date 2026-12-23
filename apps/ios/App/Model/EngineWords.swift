import OnsetText

/// The words every Onset app says the same way, asked from the engine once.
let said = words()

/// A label or help line of a setting, from the engine’s one list of settings.
enum SettingWords {
    private static let all = Dictionary(settingLabels().map { ($0.id, $0) }) { first, _ in first }
    static func label(_ id: String) -> String { all[id]?.label ?? id }
    static func help(_ id: String) -> String { all[id]?.help ?? "" }
}
