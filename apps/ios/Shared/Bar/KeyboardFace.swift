import SwiftUI

/// Everything the keyboard draws except the keys: the bar, and what sometimes stands in the place
/// of the keys.
struct KeyboardFace: View {
    let model: BarModel
    let shape: KeyboardShape
    var onPull: (CGFloat, CGFloat) -> Bool = { _, _ in false }
    var onChoose: (Suggestion) -> Void = { _ in }
    @Environment(\.accessibilityReduceMotion) private var reducesMotion

    var body: some View {
        let metrics = shape.metrics
        VStack(spacing: 0) {
            TalkBar(model: model, metrics: metrics, onPull: onPull, onChoose: onChoose)
                .padding(.top, metrics.top)
                .frame(height: metrics.stripHeight(isTall: model.state.isTall), alignment: .top)
            GeometryReader { room in
                if model.isChoosingMode {
                    ModePanel(model: model, metrics: metrics, width: room.size.width).transition(.opacity)
                } else if model.state == .fullAccessSteps {
                    FullAccessSteps(metrics: metrics).transition(.opacity)
                }
            }
            .frame(height: metrics.keysHeight)
        }
        .padding(.horizontal, Tokens.Size.keyMargin)
        .frame(maxHeight: .infinity, alignment: .top)
        .animation(BarMotion(isReduced: reducesMotion).panel, value: model.isChoosingMode)
        .animation(BarMotion(isReduced: reducesMotion).panel, value: model.state == .fullAccessSteps)
        .tint(Palette.accent)
    }
}
