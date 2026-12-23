import SwiftUI

/// A system list drawn as Onset’s cards on the canvas. Each section is one card. On a wide screen
/// the cards stay readable in the middle.
struct CardList<Content: View>: View {
    @ViewBuilder var content: Content
    @State private var width: CGFloat = 0

    static var widest: CGFloat { 600 }

    var body: some View {
        List {
            Group { content }
                .listSectionMargins(.horizontal, max(16, (width - Self.widest) / 2))
                .listRowBackground(Palette.panel)
                .listRowSeparatorTint(Palette.divider)
                .listRowInsets(EdgeInsets(top: 12, leading: 16, bottom: 12, trailing: 16))
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(Palette.canvas)
        .scrollEdgeEffectStyle(.soft, for: .all)
        .foregroundStyle(Palette.text)
        .toggleStyle(GreenSwitch())
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
    }
}

/// Violet belongs to the microphone, so switches keep the system’s green.
private struct GreenSwitch: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Toggle(configuration).toggleStyle(.switch).tint(.green)
    }
}

/// The heading above a card.
struct CardTitle: View {
    let title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(Palette.muted)
            .textCase(nil)
            .accessibilityAddTraits(.isHeader)
    }
}

/// What a screen without content says.
struct EmptyPage<Action: View>: View {
    let symbol: String
    let title: String
    let message: String
    @ViewBuilder var action: Action
    @ScaledMetric(relativeTo: .title2) private var symbolSize = 44

    var body: some View {
        ScrollView {
            VStack(spacing: 6) {
                Image(systemName: symbol)
                    .font(.system(size: symbolSize, weight: .light))
                    .foregroundStyle(Palette.muted)
                    .padding(.bottom, 8)
                    .accessibilityHidden(true)
                Text(title).font(.title2.bold()).foregroundStyle(Palette.text)
                Text(message).font(.body).foregroundStyle(Palette.muted)
                action.padding(.top, 18)
            }
            .multilineTextAlignment(.center)
            .padding(.horizontal, 40)
            .frame(maxWidth: 480)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 24)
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

/// A plain button on a card or an empty page.
struct CardButtonLabel: View {
    let title: String
    let symbol: String
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let isLarge = typeSize.isAccessibilitySize
        Label {
            Text(title).lineLimit(1)
        } icon: {
            Image(systemName: symbol).contentTransition(.symbolEffect(.replace))
        }
        .labelStyle(TightLabel(spacing: isLarge ? 12 : 7))
        .font(.subheadline.weight(.medium))
        .foregroundStyle(Palette.text)
        .padding(.horizontal, isLarge ? 20 : 13)
        .frame(maxWidth: isLarge ? .infinity : nil, minHeight: isLarge ? 56 : 36, alignment: .leading)
        .background(Palette.cardButton, in: .capsule)
        // The finger gets 44 points where the eye sees 36.
        .contentShape(Rectangle().inset(by: -4))
    }
}

struct TightLabel: LabelStyle {
    var spacing: CGFloat
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: spacing) {
            configuration.icon
            configuration.title
        }
    }
}
