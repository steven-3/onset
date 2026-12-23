import Foundation
import notify

/// "Look again." Carries nothing, and nothing depends on it arriving.
enum Signal: String, Sendable {
    case appWrote = "app.onset.dictation.link.app"
    case keyboardWrote = "app.onset.dictation.link.keyboard"
}

protocol Signals: AnyObject {
    func post(_ signal: Signal)
    /// Listens until the returned object is let go.
    func listen(for signal: Signal, _ heard: @escaping @MainActor () -> Void) -> AnyObject
}

/// Signals between processes, through Darwin's notification centre.
final class DarwinSignals: Signals {
    private final class Registration {
        var token: Int32 = NOTIFY_TOKEN_INVALID
        isolated deinit { notify_cancel(token) }
    }

    func post(_ signal: Signal) { notify_post(signal.rawValue) }

    func listen(for signal: Signal, _ heard: @escaping @MainActor () -> Void) -> AnyObject {
        let registration = Registration()
        notify_register_dispatch(signal.rawValue, &registration.token, .main) { _ in
            MainActor.assumeIsolated { heard() }
        }
        return registration
    }
}
