import SwiftUI

/// The bar while the emoji are open: the search in the place of the mode and the suggestions, as wide
/// as Dictate leaves it. While the user types what to look for, what was found stands beside it.
struct BarEmoji: View {
    let desk: EmojiDesk
    let metrics: BarMetrics

    private var isOpen: Bool { desk.place == .search }

    var body: some View {
        HStack(spacing: Tokens.Space.tight) {
            Button { if !isOpen { desk.openSearch() } } label: { field }
                .buttonStyle(.plain)
                .accessibilityLabel(BarCopy.searchEmoji).accessibilityValue(desk.query)
                .accessibilityIdentifier("emoji-search").accessibilitySortPriority(3)
            if isOpen {
                results
                Button { desk.open() } label: {
                    Image(systemName: "xmark.circle.fill").font(.system(size: metrics.text + 2))
                        .foregroundStyle(.secondary)
                        .frame(width: metrics.control).frame(maxHeight: .infinity).touchArea(Tokens.Space.unit, metrics.top)
                }
                .buttonStyle(PressStyle())
                .accessibilityLabel(BarCopy.Spoken.closeSearch).accessibilitySortPriority(1)
            }
        }
        // A tap beside a button is not meant for the empty bar, which would start a dictation.
        .background { Color.clear.contentShape(Rectangle()).onTapGesture {} }
        .padding(.leading, metrics.inset)
        .padding(.trailing, isOpen ? metrics.inset : metrics.microphoneWidth + metrics.inset + Tokens.Space.tight)
    }

    private var field: some View {
        HStack(spacing: Tokens.Space.tight) {
            Image(systemName: "magnifyingglass").font(.system(size: metrics.quietText)).foregroundStyle(.secondary)
            if isOpen {
                // The end of a long word is what the user is writing.
                Text(desk.query + (desk.query.isEmpty ? " " : "")).lineLimit(1).truncationMode(.head)
                    .overlay(alignment: .trailing) {
                        Capsule().fill(Palette.accent).frame(width: 2, height: metrics.text + 4).offset(x: 3)
                    }
            } else {
                Text(BarCopy.searchEmoji).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .font(.system(size: metrics.text))
        .padding(.horizontal, Tokens.Space.gap)
        .frame(width: isOpen ? Tokens.Size.emojiQuery : nil, height: metrics.control)
        .background(Palette.restControl, in: .capsule)
        .touchArea(0, metrics.top)
    }

    private var results: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 0) {
                ForEach(desk.found, id: \.text) { emoji in
                    Button { desk.choose(emoji) } label: {
                        Text(desk.shown(emoji)).font(.system(size: metrics.barHeight * 0.62))
                            .frame(width: metrics.barHeight, height: metrics.barHeight).contentShape(Rectangle())
                    }
                    .buttonStyle(PressStyle())
                    .accessibilityLabel(String(emoji.name))
                }
            }
        }
        .scrollIndicators(.hidden)
        .overlay(alignment: .leading) {
            if desk.found.isEmpty {
                Text(BarCopy.noEmoji).font(.system(size: metrics.quietText)).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .accessibilitySortPriority(2)
    }
}
