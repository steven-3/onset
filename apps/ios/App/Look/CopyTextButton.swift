import SwiftUI
import UIKit

enum Clipboard {
    /// False when the text did not get there, which iOS says only through the change count.
    @discardableResult
    static func copy(_ text: String) -> Bool {
        let before = UIPasteboard.general.changeCount
        UIPasteboard.general.string = text
        return UIPasteboard.general.changeCount != before
    }
}

/// Copies, and shows for a moment that it did.
struct CopyTextButton<Label: View>: View {
    let text: String
    @ViewBuilder var label: (_ isCopied: Bool) -> Label
    @State private var copies = 0
    @State private var isCopied = false

    var body: some View {
        Button {
            guard Clipboard.copy(text) else { return }
            copies += 1
        } label: {
            label(isCopied)
        }
        .buttonStyle(ShrinkStyle())
        .accessibilityLabel(isCopied ? "Copied" : "Copy")
        .sensoryFeedback(.impact(weight: .light), trigger: copies)
        .task(id: copies) {
            guard copies > 0 else { return }
            withAnimation(Moves.text) { isCopied = true }
            try? await Task.sleep(for: .seconds(Tokens.Seconds.confirmation))
            guard !Task.isCancelled else { return }
            withAnimation(Moves.text) { isCopied = false }
        }
    }
}
