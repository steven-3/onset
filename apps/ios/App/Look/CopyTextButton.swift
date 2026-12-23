import SwiftUI

/// Copies, and shows for a moment that it did.
struct CopyTextButton: View {
    let text: String
    var onCopy: () -> Void = {}
    @State private var copies = 0
    @State private var isCopied = false

    var body: some View {
        Button {
            guard Phone.copy(text) else { return }
            copies += 1
            onCopy()
        } label: {
            // As wide as the longer word, so nothing beside it moves.
            Text(said.copied).hidden()
                .overlay { Text(isCopied ? said.copied : said.copy).fixedSize().contentTransition(.opacity) }
        }
        .accessibilityLabel(isCopied ? said.copied : said.copy)
        .sensoryFeedback(.impact(weight: .light), trigger: copies)
        .task(id: copies) {
            guard copies > 0 else { return }
            withAnimation(Moves.change) { isCopied = true }
            try? await Task.sleep(for: .seconds(Tokens.Seconds.confirmation))
            guard !Task.isCancelled else { return }
            withAnimation(Moves.change) { isCopied = false }
        }
    }
}
