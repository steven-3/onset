import Foundation

/// The folder and the settings the app shares with its keyboard. Without Full Access the keyboard
/// may read them and cannot write.
nonisolated enum AppGroup {
    static let id = "group.app.onset.dictation"

    static let folder: URL = FileManager.default
        .containerURL(forSecurityApplicationGroupIdentifier: id)
        ?? URL.applicationSupportDirectory

    static var defaults: UserDefaults { UserDefaults(suiteName: id) ?? .standard }
}
