import SwiftUI

/// How things move. With Reduce Motion every move is a short fade.
enum Moves {
    /// The Dictate button becoming the bar, and going back.
    static func grow(_ reduced: Bool) -> Animation {
        reduced ? fade : .spring(duration: Tokens.Seconds.size, bounce: 0.06)
    }
    /// The bar changing what it says.
    static func change(_ reduced: Bool) -> Animation {
        reduced ? fade : .spring(duration: Tokens.Seconds.flood, bounce: 0.10)
    }
    static let text = Animation.easeOut(duration: 0.18)
    static let press = Animation.timingCurve(
        Tokens.Motion.pointerC1X, Tokens.Motion.pointerC1Y,
        Tokens.Motion.pointerC2X, Tokens.Motion.pointerC2Y, duration: 0.12)
    static let fade = Animation.easeInOut(duration: Tokens.Seconds.reduced)
}

/// Shrinks a little under the finger.
struct ShrinkStyle: ButtonStyle {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed && !reduceMotion ? Tokens.Motion.pressedScale : 1)
            .opacity(configuration.isPressed ? 0.82 : 1)
            .animation(Moves.press, value: configuration.isPressed)
    }
}
