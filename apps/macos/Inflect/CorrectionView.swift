import SwiftUI

struct CorrectionView: View {
    @Environment(Store.self) private var store
    let state: Correction

    var body: some View {
        switch state {
        case .correction(let id, let heard, let replacement):
            VStack(alignment: .leading, spacing: Space.gap) {
                Text("Remember this spelling?").font(Type.entry.weight(DesignTokens.TypeWeight.semibold))
                HStack(spacing: Space.gap) {
                    Text(heard).muted().help(heard).frame(maxWidth: .infinity, alignment: .leading)
                    Image(systemName: "arrow.right").muted().accessibilityLabel("Replace with")
                    Text(replacement).fontWeight(DesignTokens.TypeWeight.medium).foregroundStyle(Onset.text).help(replacement)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }.font(Type.entry).lineLimit(6).fixedSize(horizontal: false, vertical: true)
                    .padding(Space.gap).frame(minHeight: Space.block)
                    .background(Onset.panel, in: .rect(cornerRadius: Radius.control))
                    .overlay(RoundedRectangle(cornerRadius: Radius.control).strokeBorder(Onset.edge))
                Text("Use it in future dictations on this Mac.").foregroundStyle(Onset.secondary)
                HStack(spacing: Space.small) {
                    Spacer()
                    Button("Not now") { store.dismiss() }.buttonStyle(.quiet).keyboardShortcut(.cancelAction)
                    Button("Remember") { store.remember(id, heard: heard, replacement: replacement) }
                        .buttonStyle(.main).keyboardShortcut(.defaultAction)
                }
            }.padding(Space.menu).modifier(Prompt())
        case .remembered(let term):
            HStack(spacing: Space.gap) {
                Image(systemName: "checkmark").foregroundStyle(Onset.success).accessibilityHidden(true)
                Text("Added \(term) to Vocabulary").font(Type.label.weight(DesignTokens.TypeWeight.medium)).lineLimit(3).help(term)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: Space.small)
                Button("Undo") { store.undo() }.buttonStyle(.quiet).fixedSize().keyboardShortcut("z")
            }.padding(.horizontal, Space.menu).padding(.vertical, Space.gap).modifier(Prompt())
        }
    }
}

private struct Prompt: ViewModifier {
    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: Radius.menu)
        content.frame(width: LayoutSize.correction)
            .background(Onset.canvas, in: shape)
            .overlay(shape.strokeBorder(Onset.edge).allowsHitTesting(false))
    }
}
