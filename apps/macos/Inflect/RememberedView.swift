import SwiftUI

/// Says that "Fix a word" in History added a word.
struct RememberedView: View {
    @Environment(Store.self) private var store
    let term: String

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Radius.menu)
        HStack(spacing: Space.gap) {
            Image(systemName: "checkmark").foregroundStyle(Onset.success).accessibilityHidden(true)
            Text("Added \(term) to Vocabulary").font(Type.label.weight(DesignTokens.TypeWeight.medium)).lineLimit(3).help(term)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: Space.small)
            Button(CoreCopy.undo) { store.undo() }.buttonStyle(.quiet).fixedSize().keyboardShortcut("z")
        }.padding(.horizontal, Space.menu).padding(.vertical, Space.gap)
            .frame(width: LayoutSize.correction)
            .background(Onset.canvas, in: shape)
            .overlay(shape.strokeBorder(Onset.edge).allowsHitTesting(false))
    }
}
