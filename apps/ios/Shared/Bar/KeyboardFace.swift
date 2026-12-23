import SwiftUI

/// Everything the keyboard draws except the keys: the bar, and what sometimes stands in the place
/// of the keys.
struct KeyboardFace: View {
    let model: BarModel
    let shape: KeyboardShape
    var desk: EmojiDesk?
    var onPull: (CGFloat, CGFloat) -> Bool = { _, _ in false }
    var onChoose: (Suggestion) -> Void = { _ in }
    var onCompact: () -> Void = {}
    @Environment(\.accessibilityReduceMotion) private var reducesMotion

    var body: some View {
        let metrics = shape.metrics
        VStack(spacing: 0) {
            TalkBar(model: model, metrics: metrics, desk: desk, onPull: onPull, onChoose: onChoose, onCompact: onCompact)
                .padding(.top, metrics.top)
                .frame(height: metrics.stripHeight(isTall: model.state.isTall), alignment: .top)
            GeometryReader { _ in
                if model.isChoosingMode {
                    ModePanel(model: model, metrics: metrics).transition(.opacity)
                } else if model.state == .fullAccessSteps {
                    FullAccessSteps(metrics: metrics).transition(.opacity)
                }
            }
            .frame(height: metrics.keysHeight)
        }
        .padding(.horizontal, metrics.margin)
        .frame(maxHeight: .infinity, alignment: .top)
        .animation(Moves.change(reducesMotion), value: model.isChoosingMode)
        .animation(Moves.change(reducesMotion), value: model.state == .fullAccessSteps)
    }
}
