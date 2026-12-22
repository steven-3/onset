import OnsetText
import UIKit

/// The microphone, the recognizer and the text rules, made when they are needed and let go when
/// the keyboard is hidden.
final class KeyboardSpeech {
    let app = RemoteSession()
    private let preferences = Preferences()
    private var microphone: WebMicrophone?
    private var rules: TextEngine?
    private lazy var cleaner = Cleaner()
    private weak var host: UIView?

    /// The bar cleans the words itself: the mode may change while the user talks, and the spoken
    /// words have to be saved before anything else happens to them.
    private(set) lazy var inPlace = DictationSession(.init(
        source: { [unowned self] in openMicrophone() },
        recognizer: { AppleRecognizer() },
        language: { [preferences] in preferences.language },
        hints: { [unowned self] in textRules.hints() },
        clean: { heard, _ in heard }))

    /// Loads the page that will listen. The microphone stays closed.
    func prepare(in host: UIView) {
        self.host = host
        let microphone = openMicrophone()
        Task { try? await microphone.prepare() }
    }

    func release() {
        microphone?.view.removeFromSuperview()
        microphone = nil
        rules = nil
    }

    func clean(_ heard: String, mode: String) async -> String { await cleaner.clean(heard, mode: mode) }
    func cleanByRules(_ heard: String, mode: String) -> String { textRules.clean(heard: heard, mode: mode).text }

    private func openMicrophone() -> WebMicrophone {
        if let microphone { return microphone }
        let microphone = WebMicrophone()
        // WebKit records only for a page that is in a window.
        microphone.view.frame = CGRect(x: 0, y: 0, width: 1, height: 1)
        host?.insertSubview(microphone.view, at: 0)
        self.microphone = microphone
        return microphone
    }

    private var textRules: TextEngine {
        if let rules { return rules }
        let rules = TextEngine(
            vocabulary: Vocabulary().load(), smartFormatting: preferences.smartFormatting,
            language: preferences.language.identifier(.bcp47))
        self.rules = rules
        return rules
    }
}
