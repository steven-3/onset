import SwiftUI

struct CorrectionView: View {
    @Environment(Store.self) private var store
    let state: Correction

    var body: some View {
        switch state {
        case .correction(let id, let heard, let replacement):
            VStack(alignment: .leading, spacing: Space.gap) {
                HStack {
                    Text("Remember this spelling?").font(.system(size: TypeSize.prompt, weight: .semibold))
                    Spacer()
                    Button { store.dismiss() } label: {
                        Image(systemName: "xmark").frame(width: LayoutSize.target, height: LayoutSize.target)
                    }.buttonStyle(QuietButton()).accessibilityLabel("Dismiss suggestion")
                }
                HStack(spacing: Space.gap) {
                    Text(heard).muted().help(heard).frame(maxWidth: .infinity, alignment: .leading)
                    Image(systemName: "arrow.right").muted().accessibilityLabel("Replace with")
                    Text(replacement).fontWeight(.semibold).foregroundStyle(Onset.text).help(replacement)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }.font(Type.entry).lineLimit(6).fixedSize(horizontal: false, vertical: true)
                    .padding(Space.gap).frame(minHeight: Space.block)
                    .background(Onset.inset, in: .rect(cornerRadius: Radius.control))
                Text("Use it in future dictations on this Mac.").foregroundStyle(Onset.secondary)
                HStack(spacing: Space.section) {
                    Spacer()
                    Button("Not now") { store.dismiss() }.buttonStyle(QuietButton()).keyboardShortcut(.cancelAction)
                    Button { store.remember(id, heard: heard, replacement: replacement) } label: {
                        Text("Remember").frame(width: MenuLayout.remember - Space.section)
                    }.action(height: Space.page).keyboardShortcut(.defaultAction)
                }
            }.padding(.vertical, Space.row).padding(.horizontal, Space.menu)
                .frame(width: LayoutSize.correction).frame(minHeight: MenuLayout.correction)
                .background(Onset.canvas, in: .rect(cornerRadius: Radius.menu))
        case .remembered(let term):
            HStack(spacing: Space.gap) {
                Image(systemName: "checkmark").foregroundStyle(Onset.text).accessibilityHidden(true)
                Text("Added \(term) to Vocabulary").font(Type.label.weight(.medium)).lineLimit(3).help(term)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: Space.small)
                Button("Undo") { store.undo() }.link().fixedSize().keyboardShortcut("z")
            }.padding(.horizontal, Space.menu).padding(.vertical, Space.gap)
                .frame(width: LayoutSize.correction).frame(minHeight: MenuLayout.confirmation)
                .background(Onset.canvas, in: .rect(cornerRadius: Radius.menu))
        }
    }
}
