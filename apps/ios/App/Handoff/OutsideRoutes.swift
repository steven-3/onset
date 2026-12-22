import SwiftUI
import WidgetKit

/// Everything that reaches Onset from outside its own screens: links, intents, the keyboard. The
/// app makes one when it starts, before its first window, because iOS may start the app only to
/// run an intent.
@Observable
final class OutsideRoutes {
    enum Screen: String, Identifiable {
        case handoff
        /// Text that iOS did not let the background copy.
        case text
        var id: String { rawValue }
    }

    let listener: Listener
    /// What `outside(_:open:showDictation:)` presents.
    var screen: Screen?
    /// Goes up when the app's dictating screen should show.
    private(set) var dictationsToShow = 0

    @ObservationIgnored private let preferences: Preferences

    /// `speech` opens the app's microphone and must mix with other apps' sound. `stayReady` is the
    /// setting "Stay ready after opening Onset".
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

    /// False for a link that is not ours to handle.
    func handle(_ url: URL) -> Bool {
        guard let link = OutsideLink(url) else { return false }
        switch link {
        case .listen(let mode):
            // Before anything is drawn: the user is talking already.
            listener.start(.handoff, mode: mode ?? preferences.mode)
            screen = .handoff
        case .show:
            guard listener.isActive else { break }
            if listener.purpose == .handoff { screen = .handoff } else { dictationsToShow += 1 }
        case .copy:
            if listener.copyAgain() { screen = .text }
        }
        return true
    }

    /// iOS refused the start in the background. The app is on screen now, where it may.
    private func startInApp() async {
        screen = nil
        dictationsToShow += 1
        if await listener.toggle(mode: preferences.mode) == .needsApp {
            // Without a Live Activity, or to say on the dictating screen what is wrong.
            listener.start(.app, mode: preferences.mode)
        }
    }
}

extension View {
    /// Put this on the app's root view. `showDictation` brings the dictating screen forward; the
    /// dictation it shows is `routes.listener`, and it may be running already.
    /// `open` gets the links that lead to a page of the app.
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

    func body(content: Content) -> some View {
        content
            .onOpenURL { if !routes.handle($0) { open($0) } }
            // It may have gone up before there was a window.
            .onChange(of: routes.dictationsToShow, initial: true) { _, count in if count > 0 { showDictation() } }
            .fullScreenCover(item: $routes.screen) { screen in
                switch screen {
                case .handoff: HandoffView(listener: routes.listener) { routes.screen = nil }
                case .text: CopiedTextView(listener: routes.listener) { routes.screen = nil }
                }
            }
    }
}
