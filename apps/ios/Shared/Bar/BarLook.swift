import SwiftUI

/// The timings of section 12, or the single short fade of Reduce Motion.
struct BarMotion: Equatable {
    var isReduced: Bool

    private func unlessReduced(_ animation: Animation) -> Animation {
        isReduced ? .easeInOut(duration: Tokens.Seconds.reduced) : animation
    }
    private static func curve(_ duration: Double) -> Animation {
        .timingCurve(Tokens.Motion.curveC1X, Tokens.Motion.curveC1Y, Tokens.Motion.curveC2X, Tokens.Motion.curveC2Y,
                     duration: duration)
    }

    func flood(isOpening: Bool) -> Animation {
        unlessReduced(isOpening ? .spring(duration: Tokens.Seconds.flood, bounce: 0.10) : Self.curve(Tokens.Seconds.drain))
    }
    func mark(isOpening: Bool) -> Animation {
        unlessReduced(.timingCurve(0.33, 1, 0.68, 1, duration: isOpening ? Tokens.Seconds.morphOpen : Tokens.Seconds.morphClose))
    }
    var split: Animation { unlessReduced(.spring(duration: Tokens.Seconds.split, bounce: 0.14)) }
    var size: Animation { unlessReduced(.spring(duration: Tokens.Seconds.size, bounce: 0.06)) }
    var content: Animation { unlessReduced(.easeOut(duration: 0.13)) }
    var panel: Animation { unlessReduced(.easeInOut(duration: 0.15)) }

    static let press = Animation.timingCurve(
        Tokens.Motion.pointerC1X, Tokens.Motion.pointerC1Y, Tokens.Motion.pointerC2X, Tokens.Motion.pointerC2Y,
        duration: 0.12)
}

/// The violet: the Dictate button at rest, the whole bar while the microphone is open.
nonisolated struct FloodShape: Shape {
    /// 0 covers the button, 1 the bar.
    var opening: CGFloat
    var buttonWidth: CGFloat
    var inset: CGFloat
    var radius: CGFloat

    var animatableData: AnimatablePair<AnimatablePair<CGFloat, CGFloat>, AnimatablePair<CGFloat, CGFloat>> {
        get { .init(.init(opening, buttonWidth), .init(inset, radius)) }
        set {
            (opening, buttonWidth) = (newValue.first.first, newValue.first.second)
            (inset, radius) = (newValue.second.first, newValue.second.second)
        }
    }

    func path(in rect: CGRect) -> Path {
        let closed = 1 - opening
        let edge = max(0, inset * closed)
        let lead = max(0, (rect.width - buttonWidth - inset) * closed)
        let area = CGRect(
            x: rect.minX + lead, y: rect.minY + edge,
            width: max(0, rect.width - lead - edge), height: max(0, rect.height - 2 * edge))
        let corner = min(area.height / 2, radius - edge)
        return Path(roundedRect: area, cornerRadius: max(0, corner), style: .circular)
    }
}

/// Glass, or a solid fill with a clear edge for those who asked for less transparency.
struct BarSurface: ViewModifier {
    var radius: CGFloat
    @Environment(\.accessibilityReduceTransparency) private var reducesTransparency
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .circular)
        if reducesTransparency || contrast == .increased {
            content.clipShape(shape)
                .background(Palette.inset, in: shape)
                .overlay { shape.strokeBorder(Palette.controlEdge, lineWidth: 1).allowsHitTesting(false) }
        } else {
            content.clipShape(shape).glassEffect(.regular.interactive(), in: shape)
        }
    }
}

struct PressStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? Tokens.Motion.pressedScale : 1)
            .animation(BarMotion.press, value: configuration.isPressed)
    }
}

extension View {
    /// The two-finger double tap of VoiceOver.
    func onMagicTap(_ action: @escaping () -> Void) -> some View {
        #if os(iOS)
        accessibilityAction(.magicTap, action)
        #else
        self
        #endif
    }

    /// Makes a control easier to hit than it looks, without moving anything.
    func touchArea(_ horizontal: CGFloat, _ vertical: CGFloat) -> some View {
        padding(.horizontal, horizontal).padding(.vertical, vertical)
            .contentShape(Rectangle())
            .padding(.horizontal, -horizontal).padding(.vertical, -vertical)
    }

    /// The bar’s text stops growing at some size. Whoever needs it larger holds the button.
    func largeContent(_ title: String, symbol: String) -> some View {
        accessibilityShowsLargeContentViewer { Label(title, systemImage: symbol) }
    }
}
