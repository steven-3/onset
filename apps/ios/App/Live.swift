import SwiftUI

/// The app as the user has it: the real microphone, Apple’s recognizer, the shared folder.
final class Live {
    let model: AppModel
    /// Owns the one dictation of the app, whoever starts it: the app, the Action Button or the keyboard.
    let routes: OutsideRoutes

    init() {
        let (settings, library, preferences) = (AppSettings(), Library(), Preferences())
        let cleaner = Cleaner(rewriter: AppleRewriter(isWanted: { preferences.rewritesWithApple }))
        let routes = OutsideRoutes(
            speech: .init(
                source: {
                    cleaner.prepare(mode: preferences.mode)
                    return SpeechParts.microphone(AppMicrophone())
                },
                recognizer: { SpeechParts.recognizer() },
                language: { preferences.language },
                hints: { cleaner.hints },
                clean: { await cleaner.clean($0, mode: $1) },
                ownVoice: { SpeechParts.ownVoice(preferences) }),
            stayReady: { preferences.readyMinutes > 0 ? .seconds(preferences.readyMinutes * 60) : nil })
        let listener = routes.listener
        self.routes = routes
        settings.onReadyTimeChange = { listener.readyTimeChanged() }
        model = AppModel(
            settings: settings, library: library,
            talk: .init(listener: listener, clean: { await cleaner.clean($0, mode: $1) }, copy: Phone.copy),
            speech: .apple())
        model.soundForMeasuring = { listener.soundForMeasuring() }
        NewNoteIntent.start = model.newNote
    }
}

private extension SpeechLanguage.Service {
    static func apple() -> Self {
        Self(
            supported: { await SpeechCatalog.current().languages },
            isInstalled: { await SpeechCatalog.current().model(for: $0)?.isInstalled == true },
            install: { language, progress in
                guard let found = await SpeechCatalog.current().model(for: language) else {
                    throw ListeningProblem.languageUnavailable
                }
                try await found.model.install(progress: progress)
            })
    }
}
