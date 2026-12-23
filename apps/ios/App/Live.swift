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
                clean: { await cleaner.clean($0, mode: $1) }),
            stayReady: { preferences.readyMinutes > 0 ? .seconds(preferences.readyMinutes * 60) : nil })
        let listener = routes.listener
        self.routes = routes
        settings.onReadyTimeChange = { listener.readyTimeChanged() }
        model = AppModel(
            settings: settings, library: library,
            talk: .init(
                session: listener,
                clean: { await cleaner.clean($0, mode: $1) },
                copy: Phone.copy,
                kept: {
                    listener.outcome.flatMap {
                        $0.purpose == .note ? nil : AppTalk.Kept(
                            id: $0.id, delivered: $0.delivered, isForKeyboard: $0.purpose.isForKeyboard)
                    }
                }),
            speech: .apple())
        NewNoteIntent.start = model.newNote
    }
}

private extension SpeechLanguage.Service {
    static func apple() -> Self {
        let languages = SpeechLanguages()
        return Self(
            supported: {
                await languages.refresh()
                return languages.all.map(\.locale)
            },
            isInstalled: { languages.language(for: $0)?.state == .installed },
            install: { locale, progress in
                let watch = Task {
                    while !Task.isCancelled {
                        if case .downloading(let share) = languages.language(for: locale)?.state { progress(share) }
                        try? await Task.sleep(for: .milliseconds(200))
                    }
                }
                defer { watch.cancel() }
                await languages.download(locale)
                switch languages.language(for: locale)?.state {
                case .installed: return
                case .failed(let problem): throw problem
                default: throw ListeningProblem.languageUnavailable
                }
            })
    }
}
