import SwiftUI

/// The edge of a field, which the focus ring replaces while the caret is in it.
struct FieldOutline: ViewModifier {
    @Environment(\.previewInteraction) private var interaction
    @Environment(\.isEnabled) private var enabled
    @FocusState private var focused: Bool
    @Environment(\.colorSchemeContrast) private var contrast
    func body(content: Content) -> some View {
        let ring = focused || interaction == .focus
        content.focused($focused)
            .background(Onset.button, in: .rect(cornerRadius: Radius.row))
            .overlay(RoundedRectangle(cornerRadius: Radius.row)
                .strokeBorder(ring ? Onset.focus : contrast == .increased ? Onset.secondary : Onset.rule, lineWidth: ring ? Space.optical : Space.hairline)
                .allowsHitTesting(false))
            .opacity(enabled ? 1 : DesignTokens.Motion.disabledOpacity)
    }
}

/// A line to type in. `label` is for VoiceOver: show it above with `.labeled(_:)`.
struct LineField: View {
    let label: String
    @Binding var text: String
    let example: String

    init(_ label: String, text: Binding<String>, example: String = "") {
        self.label = label
        _text = text
        self.example = example
    }

    var body: some View {
        TextField(label, text: $text, prompt: Text(example).foregroundColor(Onset.muted))
            .accessibilityLabel(label).field()
    }
}

extension View {
    /// The look of a line to type in, for one that holds more than a `LineField`.
    func field() -> some View {
        textFieldStyle(.plain).font(Type.label).padding(.horizontal, Space.gap)
            .frame(height: LayoutSize.field).modifier(FieldOutline())
    }
    /// A symbol button at the right end of a field, as far from its edge as from the top.
    func fieldEnd() -> some View { padding(.trailing, Space.optical - Space.gap) }
    /// Text of several lines to type in.
    func fieldArea() -> some View {
        textFieldStyle(.plain).font(Type.label).lineSpacing(Space.unit).scrollContentBackground(.hidden)
            .padding(.horizontal, Space.gap).padding(.vertical, Space.inset).modifier(FieldOutline())
    }
    /// The name of a field, above it.
    func labeled(_ label: String, group: Bool = false) -> some View {
        VStack(alignment: .leading, spacing: Space.small) {
            Text(label).font(Type.control).foregroundStyle(Onset.secondary)
            if group { self } else { accessibilityLabel(label) }
        }
    }
}

struct SearchField: View {
    @Environment(\.previewInteraction) private var interaction
    @Environment(Store.self) private var store
    let title: String
    @Binding var query: String
    /// Edit > Find in History puts the caret in this field.
    var history = false
    @FocusState private var focused: Bool
    var body: some View {
        HStack(spacing: Space.small) {
            Image(systemName: "magnifyingglass").muted().accessibilityHidden(true)
            TextField(title, text: $query, prompt: Text(title).foregroundColor(Onset.muted))
                .textFieldStyle(.plain).focused($focused).accessibilityLabel(title)
                .onExitCommand { query = ""; focused = false }
                .onAppear(perform: find).onChange(of: store.findInHistory, find)
            if !query.isEmpty {
                Button("Clear search", systemImage: "xmark.circle.fill") { query = "" }
                    .buttonStyle(.icon).fieldEnd()
            }
        }.font(Type.body).padding(.horizontal, Space.card)
            .frame(width: LayoutSize.search, height: Space.group)
            .glass(.search, in: Capsule())
            .overlay {
                if focused || interaction == .focus {
                    Capsule().strokeBorder(Onset.focus, lineWidth: Space.optical).allowsHitTesting(false)
                }
            }
    }

    private func find() {
        guard history, store.findInHistory else { return }
        store.findInHistory = false
        focused = true
    }
}
