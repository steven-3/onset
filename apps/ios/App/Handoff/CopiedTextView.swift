import SwiftUI

/// After "Tap to copy": the text, on the clipboard now that Onset is on screen.
struct CopiedTextView: View {
    let listener: Listener
    let close: () -> Void

    private var isCopied: Bool { listener.outcome?.delivered == true }

    var body: some View {
        NavigationStack {
            ScrollView {
                Text(listener.outcome?.result.text ?? "")
                    .font(.title.weight(.semibold))
                    .foregroundStyle(Palette.text)
                    .textSelection(.enabled)
                    .frame(maxWidth: 600, alignment: .leading)
                    .frame(maxWidth: .infinity)
                    .padding(24)
            }
            .background(Palette.canvas)
            .safeAreaInset(edge: .bottom) {
                Group {
                    if isCopied {
                        Label(OutsideWords.copiedToClipboard, systemImage: "checkmark")
                            .font(.subheadline.weight(.medium)).foregroundStyle(Palette.muted)
                    } else {
                        CopyButton(text: listener.outcome?.result.text ?? "")
                    }
                }
                .padding(.horizontal, 21).padding(.bottom, 12)
            }
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(OutsideWords.done, action: close) }
            }
        }
    }
}
