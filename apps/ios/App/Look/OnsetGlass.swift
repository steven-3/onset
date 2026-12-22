import SwiftUI

/// Liquid Glass for the few things that float: the bar, the buttons beside it, and Undo. Where the
/// user asked for less transparency or more contrast it is a solid shape with an edge.
private struct OnsetGlass<S: Shape>: ViewModifier {
    let shape: S
    let isViolet: Bool
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        if reduceTransparency || contrast == .increased {
            content
                .background(isViolet ? Palette.accent : Palette.inset, in: shape)
                .overlay { shape.stroke(Palette.controlEdge, lineWidth: isViolet ? 0 : 1) }
        } else {
            content.glassEffect(
                isViolet ? .regular.tint(Palette.accent).interactive() : .regular.interactive(), in: shape)
        }
    }
}

extension View {
    func onsetGlass(violet: Bool = false, in shape: some Shape = .capsule) -> some View {
        modifier(OnsetGlass(shape: shape, isViolet: violet))
    }
}
