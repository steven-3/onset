import SwiftUI

extension AppModel {
    /// The app as the user has it: the real microphone, Apple’s recognizer, the shared folder.
    static func live() -> AppModel {
        let settings = AppSettings()
        let library = Library()
        let session = DictationSession(.init(
            source: { AppMicrophone() },
            recognizer: { AppleRecognizer() },
            language: { settings.language },
            hints: { library.terms.map(\.term) },
            // The mode chosen last counts for the whole dictation, also when it changed on the way.
            clean: { heard, _ in await Cleaner().clean(heard, mode: settings.mode) }))
        return AppModel(
            settings: settings, library: library,
            talk: .init(
                session: session,
                clean: { await Cleaner().clean($0, mode: $1) },
                copy: { Clipboard.copy($0) }),
            speech: .init(
                supported: { await SpeechLanguages.supported() },
                isInstalled: { await SpeechLanguages.isInstalled($0) },
                install: { try await SpeechLanguages.install($0, progress: $1) }))
    }
}
