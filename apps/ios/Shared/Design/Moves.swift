import SwiftUI

/// How things move. With Reduce Motion every move is a short fade.
enum Moves {
    static let change = curve(Tokens.Seconds.change)
    static let press = Animation.timingCurve(
        Tokens.Motion.pointerC1X, Tokens.Motion.pointerC1Y,
        Tokens.Motion.pointerC2X, Tokens.Motion.pointerC2Y, duration: Tokens.Seconds.pointer)
    private static let fade = Animation.easeInOut(duration: Tokens.Seconds.reduced)

    static func change(_ isReduced: Bool) -> Animation { isReduced ? fade : change }
    /// A change of size, such as the Dictate button becoming the bar.
    static func grow(_ isReduced: Bool) -> Animation { isReduced ? fade : curve(Tokens.Seconds.grow) }

    private static func curve(_ duration: Double) -> Animation {
        .timingCurve(
            Tokens.Motion.curveC1X, Tokens.Motion.curveC1Y,
            Tokens.Motion.curveC2X, Tokens.Motion.curveC2Y, duration: duration)
    }
}

/// Shrinks a little under the finger. For what the system has no button style for.
struct PressStyle: ButtonStyle {
    @Environment(\.accessibilityReduceMotion) private var reducesMotion

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed && !reducesMotion ? Tokens.Motion.pressedScale : 1)
            .opacity(configuration.isPressed && reducesMotion ? Tokens.Motion.pressedOpacity : 1)
            .animation(Moves.press, value: configuration.isPressed)
    }
}
