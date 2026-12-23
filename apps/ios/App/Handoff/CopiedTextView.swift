import SwiftUI

/// Text that waited until Onset is on screen. After "Tap to copy" it is on the clipboard by now.
struct CopiedTextView: View {
    let text: String
    var title = ""
    var isCopied = false
    var onCopy: () -> Void = {}
    let close: () -> Void

    var body: some View {
        NavigationStack {
            ScrollView {
                Text(text)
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
                        CopyTextButton(text: text, onCopy: onCopy).buttonStyle(.main)
                    }
                }
                .padding(.horizontal, Tokens.Size.appMargin).padding(.bottom, Tokens.Space.gap)
            }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(OutsideWords.done, action: close) }
            }
        }
    }
}
