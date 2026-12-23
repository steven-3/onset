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
                    .talkWords()
                    .textSelection(.enabled)
                    .frame(maxWidth: Tokens.Size.readableWidth, alignment: .leading)
                    .frame(maxWidth: .infinity)
                    .padding(Tokens.Space.section)
            }
            .background(Palette.canvas)
            .safeAreaBar(edge: .bottom) {
                Group {
                    if isCopied {
                        ReadyLabel(said.copiedToClipboard).font(.button).foregroundStyle(Palette.muted)
                    } else {
                        CopyTextButton(text: listener.outcome?.result.text ?? "").buttonStyle(.main)
                    }
                }
                .padding(.horizontal, Tokens.Size.appMargin).padding(.bottom, Tokens.Space.gap)
            }
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(OutsideWords.done, action: close) }
            }
        }
    }
}
