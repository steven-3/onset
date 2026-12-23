import SwiftUI

/// One dictation in History: two quiet lines, or open with everything the user can do with it.
struct DictationRow: View {
    let dictation: Dictation
    let isOpen: Bool
    @Binding var showsSpoken: Bool
    /// Opens or closes the row. The newest has nothing to toggle.
    var toggle: (() -> Void)?
    var fix: () -> Void

    @Environment(\.dynamicTypeSize) private var typeSize

    private var text: String { showsSpoken ? dictation.heard : dictation.text }

    var body: some View {
        if isOpen { open } else { closed }
    }

    private var closed: some View {
        HStack(spacing: 10) {
            Button { toggle?() } label: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(text).font(.words).foregroundStyle(Palette.text)
                        .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                    details
                }
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHint("Shows the whole dictation")
            CopyTextButton(text: text) { isCopied in
                Image(systemName: isCopied ? "checkmark" : "doc.on.doc")
                    .contentTransition(.symbolEffect(.replace))
                    .foregroundStyle(Palette.muted)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
            }
            .buttonStyle(PressStyle())
            .padding(.trailing, -10)
        }
    }

    private var open: some View {
        VStack(alignment: .leading, spacing: 13) {
            VStack(alignment: .leading, spacing: 7) {
                Text(text)
                    .font(.words)
                    .foregroundStyle(Palette.text)
                    .contentTransition(.opacity)
                    .fixedSize(horizontal: false, vertical: true)
                details
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
            .onTapGesture { toggle?() }
            .accessibilityElement(children: .combine)
            buttons
        }
        .padding(.vertical, 3)
    }

    @ViewBuilder private var buttons: some View {
        if typeSize.isAccessibilitySize {
            VStack(spacing: 8) { actions }
        } else {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { actions }
                VStack(alignment: .leading, spacing: 8) { actions }
            }
        }
    }

    @ViewBuilder private var actions: some View {
        CopyTextButton(text: text) { isCopied in
            Label(isCopied ? "Copied" : "Copy", systemImage: isCopied ? "checkmark" : "doc.on.doc")
                .contentTransition(.symbolEffect(.replace))
        }
        .buttonStyle(.mainInRow)
        Button(showsSpoken ? "Cleaned" : "Original", systemImage: "arrow.left.arrow.right") {
            withAnimation(Moves.change) { showsSpoken.toggle() }
        }
        .buttonStyle(.inRow)
        .accessibilityHint(showsSpoken ? "Shows the text Onset wrote" : "Shows your exact words")
        Button("Fix a word", systemImage: "pencil", action: fix).buttonStyle(.inRow)
    }

    /// “Not pasted · 8:20 · Clean · 0:05”. One text, so it wraps at large sizes.
    private var details: some View {
        Group {
            if dictation.delivered {
                Text(dictation.details)
            } else {
                Text("\(undelivered) · \(dictation.details)")
            }
        }
        .font(.help.monospacedDigit())
        .foregroundStyle(Palette.muted)
    }

    private var undelivered: Text {
        Text("\(Image(systemName: "tray.and.arrow.down")) \(said.notPasted)")
            .fontWeight(.semibold)
            .foregroundStyle(Palette.text)
    }
}
