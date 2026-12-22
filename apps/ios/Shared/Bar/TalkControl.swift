import SwiftUI

/// Dictate, and in the same place Stop. One view for both, so that the finger that starts a
/// dictation is still on it when it lifts.
struct TalkControl: View {
    let model: BarModel
    let metrics: BarMetrics
    let face: BarFace
    /// Only the microphone, to leave room for suggestions.
    let isNarrow: Bool

    @GestureState private var isDown = false
    @Environment(\.layoutDirection) private var direction

    private var width: CGFloat {
        switch face {
        case .tall: metrics.tallControl
        case .live, .held: metrics.control
        default: isNarrow ? metrics.microphoneWidth : metrics.dictateWidth
        }
    }
    private var inset: CGFloat { face == .tall ? metrics.tallInset : metrics.inset }
    private var isStop: Bool { face == .live || face == .tall }

    var body: some View {
        ZStack {
            if face.isViolet {
                StopGlyph(isHeld: model.state.talk?.isHeld == true, size: face == .tall ? metrics.tallControl : metrics.control, metrics: metrics)
                    .transition(.opacity)
            } else {
                DictateLabel(metrics: metrics, isNarrow: isNarrow, hasFullAccess: model.hasFullAccess)
                    .transition(.opacity)
            }
        }
        .frame(width: width, height: face == .tall ? metrics.tallControl : metrics.control)
        .scaleEffect(isDown ? Tokens.Motion.pressedScale : 1)
        .animation(BarMotion.press, value: isDown)
        // Up to the edge of the screen and down to halfway to the keys.
        .padding(.trailing, inset + Tokens.Size.keyMargin)
        .padding(.leading, isStop ? 8 : 0)
        .frame(maxHeight: .infinity)
        .padding(.vertical, metrics.top)
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0, coordinateSpace: .global)
                .updating($isDown) { _, isDown, _ in isDown = true }
                .onChanged { value in
                    let distance = value.translation.width
                    model.handle(.talkMoved(direction == .rightToLeft ? distance : -distance))
                })
        .onChange(of: isDown) { _, isDown in model.handle(isDown ? .talkPressed : .talkReleased) }
        .padding(.vertical, -metrics.top)
        .padding(.trailing, -Tokens.Size.keyMargin)
        .modifier(TalkSpeech(model: model, isStop: isStop))
    }
}

/// Reads the time spoken, which nobody else in the bar does.
private struct TalkSpeech: ViewModifier {
    let model: BarModel
    let isStop: Bool

    func body(content: Content) -> some View {
        content
            .largeContent(isStop ? BarCopy.stop : BarCopy.dictate, symbol: isStop ? "stop.fill" : "mic.fill")
            .accessibilityElement(children: .ignore)
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel(isStop ? BarCopy.stop : model.hasFullAccess ? BarCopy.dictate : BarCopy.Spoken.dictateNeedsAccess)
            .accessibilityValue(isStop ? BarCopy.Spoken.spoken(model.secondsSpoken) : "")
            .accessibilityHint(isStop || !model.hasFullAccess ? "" : BarCopy.Spoken.dictateHint)
            .accessibilityInputLabels([isStop ? BarCopy.stop : BarCopy.dictate])
            .accessibilityIdentifier(isStop ? "stop" : "dictate")
            .accessibilityAction {
                model.handle(.talkPressed)
                model.handle(.talkReleased)
            }
            // While listening Stop comes first, at rest Dictate comes last.
            .accessibilitySortPriority(isStop ? 5 : 1)
    }
}

private struct DictateLabel: View {
    let metrics: BarMetrics
    let isNarrow: Bool
    let hasFullAccess: Bool

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: hasFullAccess ? "mic.fill" : "mic.slash")
                .font(.system(size: metrics.text + 1, weight: .medium))
                .frame(width: metrics.text + 2)
            if !isNarrow {
                Text(BarCopy.dictate).font(.system(size: metrics.text, weight: .semibold)).lineLimit(1).fixedSize()
            }
        }
        .foregroundStyle(hasFullAccess ? AnyShapeStyle(Palette.onAccent) : AnyShapeStyle(.primary))
    }
}

/// The dark circle: a square to tap, or the microphone under a finger that holds.
private struct StopGlyph: View {
    let isHeld: Bool
    let size: CGFloat
    let metrics: BarMetrics

    var body: some View {
        ZStack {
            Circle().fill(Palette.onAccent)
            if isHeld {
                Image(systemName: "mic.fill").font(.system(size: metrics.text + 1, weight: .medium))
            } else {
                RoundedRectangle(cornerRadius: Tokens.Size.stopGlyphRadius, style: .continuous)
                    .frame(width: Tokens.Size.stopGlyph, height: Tokens.Size.stopGlyph)
            }
        }
        .foregroundStyle(Palette.accent)
        .frame(width: size, height: size)
    }
}
