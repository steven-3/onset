import UIKit

/// The keyboard’s root. iOS draws the backdrop behind it.
final class KeyboardView: UIInputView, UIInputViewAudioFeedback {
    /// Without this `playInputClick` is silent.
    var enableInputClicksWhenVisible = true

    init() {
        super.init(frame: .zero, inputViewStyle: .keyboard)
        allowsSelfSizing = true
        // iOS gives a keyboard no touch where all of it is fully clear, so taps between two keys
        // were lost. Nobody can see this much white.
        backgroundColor = UIColor(white: 1, alpha: 0.004)
    }
    required init?(coder: NSCoder) { nil }
}
