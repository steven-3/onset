import UIKit

/// The microphone, the recognizer and the text rules, made when they are needed and let go when
/// the keyboard is hidden.
final class KeyboardSpeech {
    let app: RemoteSession
    private let hasFullAccess: () -> Bool
    private let preferences = Preferences()
    private var microphone: WebMicrophone?
    private weak var host: UIView?

    private lazy var cleaner = Cleaner(
        rewriter: AppleRewriter(isWanted: { [preferences] in preferences.rewritesWithApple }))
    /// At once, for words that have to be safe before anything else happens to them.
    private lazy var rules = Cleaner(rewriter: nil)

    init(hasFullAccess: @escaping () -> Bool, isFieldPrivate: @escaping () -> Bool) {
        self.hasFullAccess = hasFullAccess
        app = RemoteSession(.init(isFieldPrivate: isFieldPrivate))
    }

    /// The bar cleans the words itself: the mode may change while the user talks, and the spoken
    /// words have to be saved before anything else happens to them.
    private(set) lazy var inPlace = DictationSession(.init(
        source: { [unowned self] in
            cleaner.prepare(mode: preferences.mode)
            return SpeechParts.microphone(openMicrophone())
        },
        recognizer: { SpeechParts.recognizer() },
        language: { [preferences] in preferences.language },
        hints: { [unowned self] in rules.hints },
        clean: { heard, _ in heard }))

    /// Loads the page that will listen, and the recognizer. The microphone stays closed.
    func prepare(in host: UIView) {
        self.host = host
        let microphone = openMicrophone()
        Task { try? await microphone.prepare() }
        Task { [preferences] in await AppleRecognizer.prepare(language: preferences.language) }
    }

    func release() {
        microphone?.view.removeFromSuperview()
        microphone = nil
    }

    func clean(_ heard: String, mode: String) async -> String { await cleaner.clean(heard, mode: mode) }
    func cleanByRules(_ heard: String, mode: String) -> String { rules.cleanByRules(heard, mode: mode) }

    private func openMicrophone() -> WebMicrophone {
        if let microphone { return microphone }
        let microphone = WebMicrophone(hasFullAccess: hasFullAccess)
        // WebKit records only for a page that is in a window.
        microphone.view.frame = CGRect(x: 0, y: 0, width: 1, height: 1)
        host?.insertSubview(microphone.view, at: 0)
        self.microphone = microphone
        return microphone
    }
}
