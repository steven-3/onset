import UIKit

/// The keyboard’s root. iOS draws the backdrop, so nothing here has a background.
final class KeyboardView: UIInputView, UIInputViewAudioFeedback {
    /// Without this `playInputClick` is silent.
    var enableInputClicksWhenVisible: Bool { true }

    init() {
        super.init(frame: .zero, inputViewStyle: .keyboard)
        allowsSelfSizing = true
        backgroundColor = .clear
    }
    required init?(coder: NSCoder) { nil }
}
