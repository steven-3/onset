import SwiftUI
import WidgetKit

/// Everything that reaches Onset from outside its own screens: links, intents, the keyboard. The
/// app makes one when it starts, before its first window, because iOS may start the app only to
/// run an intent.
@Observable
final class OutsideRoutes {
    enum Screen: Hashable, Identifiable {
        case handoff(DictationPurpose)
        /// Text that iOS did not let the background copy.
        case text
        /// Words that iOS cut short, with History off.
        case rescued(String, [UUID])
        /// One handoff after the other is the same screen.
        var id: Self { if case .handoff = self { .handoff(.handoff) } else { self } }
    }

    let listener: Listener
    /// What `outside(_:open:showDictation:)` presents.
    var screen: Screen?
    /// Goes up when the app's dictating screen should show.
    private(set) var dictationsToShow = 0

    @ObservationIgnored private let preferences: Preferences

    /// `speech` opens the app's microphone and must mix with other apps' sound. `stayReady` is the
    /// setting "Stay ready after a dictation".
    convenience init(
        speech: DictationSession.Parts, preferences: Preferences = Preferences(),
        stayReady: @escaping () -> Duration?
    ) {
        var parts = Listener.Parts(
            speech: speech, savesHistory: { preferences.saveHistory }, stayReady: stayReady,
            copy: Phone.copy, glance: IslandDisplay(), stayAwake: Phone.stayAwake)
        #if DEBUG
        let stage = OutsideStage.asked
        if let stage {
            (parts.speech, parts.savesHistory, parts.stayReady) = (stage.speech, { false }, { nil })
            parts.copy = { _ in true }
        }
        #endif
        self.init(Listener(parts), preferences)
        #if DEBUG
        stage?.show(self)
        #endif
    }

    init(_ listener: Listener, _ preferences: Preferences) {
        (self.listener, self.preferences) = (listener, preferences)
        listener.onRunningChange = {
            ControlCenter.shared.reloadControls(ofKind: DictateControlKind.id)
        }
        OutsideActions.current = OutsideActions(
            toggle: { await listener.toggle(mode: preferences.mode) },
            startInApp: { [weak self] in await self?.startInApp() },
            stop: { await listener.finish() },
            cancel: { listener.cancel() })
    }

    func handle(_ url: URL) {
        switch OutsideLink(url) {
        case .listen(let mode, let isPrivate):
            // Before anything is drawn: the user is talking already.
            let purpose = isPrivate ? DictationPurpose.privateHandoff : .handoff
            listener.start(purpose, mode: mode ?? preferences.mode)
            screen = .handoff(purpose)
        case .show:
            guard listener.isActive, let purpose = listener.purpose else { break }
            if purpose.isHandoff { screen = .handoff(purpose) } else { dictationsToShow += 1 }
        case .copy:
            if listener.copyAgain() { screen = .text }
        case nil: break
        }
    }

    func cameToFront() {
        // Before History is read again.
        listener.look()
        Task {
            await listener.rescue?.value
            guard !listener.isActive else { return }
            if screen == nil, !listener.rescued.isEmpty {
                let words = listener.rescued
                screen = .rescued(words.map(\.result.text).joined(separator: "\n\n"), words.map(\.id))
            }
            // The first words of the next dictation show sooner.
            await AppleRecognizer.prepare(language: preferences.language)
        }
    }

    /// iOS refused the start in the background. The app is on screen now, where it may.
    private func startInApp() async {
        screen = nil
        dictationsToShow += 1
        if await listener.toggle(mode: preferences.mode) == .needsApp {
            // Without a Live Activity, or to say on the dictating screen what is wrong.
            listener.start(.app, mode: preferences.mode)
            // It is another one than the page may show by now.
            dictationsToShow += 1
        }
    }
}

extension View {
    /// Put this on the app's root view. `showDictation` brings the dictating screen forward; the
    /// dictation it shows is `routes.listener`, and it may be running already.
    /// `open` gets every link first, for the page of the app it may lead to.
    func outside(
        _ routes: OutsideRoutes, open: @escaping (URL) -> Void, showDictation: @escaping () -> Void
    ) -> some View {
        modifier(OutsideScreens(routes: routes, open: open, showDictation: showDictation))
    }
}

private struct OutsideScreens: ViewModifier {
    @Bindable var routes: OutsideRoutes
    let open: (URL) -> Void
    let showDictation: () -> Void
    @Environment(\.scenePhase) private var scenePhase

    func body(content: Content) -> some View {
        content
            .onOpenURL {
                open($0)
                routes.handle($0)
            }
            // It may have gone up before there was a window.
            .onChange(of: routes.dictationsToShow, initial: true) { _, count in if count > 0 { showDictation() } }
            .onChange(of: scenePhase, initial: true) { if scenePhase == .active { routes.cameToFront() } }
            .fullScreenCover(item: $routes.screen) { screen in
                switch screen {
                case .handoff(let purpose):
                    HandoffView(listener: routes.listener, purpose: purpose) { routes.screen = nil }
                case .text:
                    CopiedTextView(
                        text: routes.listener.outcome?.result.text ?? "",
                        isCopied: routes.listener.outcome?.delivered == true) { routes.screen = nil }
                case .rescued(let text, let ids):
                    CopiedTextView(
                        text: text, title: OutsideWords.stopped,
                        onCopy: { routes.listener.dropRescued(ids) }
                    ) {
                        routes.listener.dropRescued(ids)
                        routes.screen = nil
                    }
                }
            }
    }
}
