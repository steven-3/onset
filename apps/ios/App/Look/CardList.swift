import SwiftUI

/// The system’s grouped list in Onset’s colours: cards on the canvas. On a wide screen the cards
/// stay readable in the middle.
struct CardList<Content: View>: View {
    @ViewBuilder var content: Content
    @State private var margin: CGFloat?

    var body: some View {
        List {
            Group { content }
                .listSectionMargins(.horizontal, margin)
                .listRowBackground(Palette.panel)
                .listRowSeparatorTint(Palette.divider)
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(Palette.canvas)
        .foregroundStyle(Palette.text)
        .toggleStyle(OnsetSwitch())
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width in
            let spare = (width - Tokens.Size.readableWidth) / 2
            margin = spare > Tokens.Space.row ? spare : nil
        }
    }
}

/// The system’s switch in Onset’s blue. A tint on the list would also colour its buttons.
struct OnsetSwitch: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Toggle(configuration).toggleStyle(.switch).tint(Palette.accent)
    }
}

/// The name of a group, as the header of its section. The system sets its type.
struct CardTitle: View {
    let title: String
    init(_ title: String) { self.title = title }

    var body: some View { Text(title).foregroundStyle(Palette.secondary) }
}

/// The name of a thing and a quieter line under it.
struct TwoLines: View {
    let name: String
    let line: String

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.optical) {
            Text(name).font(.words).foregroundStyle(Palette.text)
            if !line.isEmpty { Text(line).font(.help).foregroundStyle(Palette.muted) }
        }
        .multilineTextAlignment(.leading)
    }
}

/// Something is done or in place: a green check before the words.
struct ReadyLabel: View {
    let title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        Label { Text(title) } icon: { Image(systemName: "checkmark").foregroundStyle(Palette.success) }
    }
}

/// Delete behind a row that is swiped. The tint of the app would hide its symbol.
struct SwipeDelete: View {
    let action: () -> Void

    var body: some View {
        Button(said.delete, systemImage: "trash", role: .destructive, action: action).tint(Palette.swipeDelete)
    }
}

/// The help under a group.
struct Footnote: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View { Text(text).font(.help).foregroundStyle(Palette.muted) }
}

extension View {
    /// Room above what stands at the top of a screen without a navigation bar. On its side a phone
    /// has no safe area there.
    func clearsTopEdge() -> some View { modifier(TopEdge()) }
}

private struct TopEdge: ViewModifier {
    @Environment(\.verticalSizeClass) private var height

    func body(content: Content) -> some View {
        content.padding(.top, height == .compact ? Tokens.Space.small : 0)
    }
}

/// What a page says while it has nothing to show, and at most one button.
struct EmptyPage<Action: View>: View {
    let symbol: String
    let title: String
    let message: String
    @ViewBuilder var action: Action

    var body: some View {
        ScrollView {
            ContentUnavailableView {
                Label { Text(title).foregroundStyle(Palette.text) } icon: {
                    Image(systemName: symbol).foregroundStyle(Palette.muted)
                }
            } description: {
                Text(message).foregroundStyle(Palette.muted)
            } actions: {
                action
            }
        }
        .defaultScrollAnchor(.center, for: .alignment)
        .scrollBounceBehavior(.basedOnSize)
        .background(Palette.canvas)
    }
}

extension EmptyPage where Action == EmptyView {
    init(symbol: String, title: String, message: String) {
        self.init(symbol: symbol, title: title, message: message) { EmptyView() }
    }
}
