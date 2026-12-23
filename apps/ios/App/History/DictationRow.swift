import SwiftUI

/// One dictation in History: the words, a quiet line and the time. The open row has everything the
/// user can do with it.
struct DictationRow: View {
    let dictation: Dictation
    let isOpen: Bool
    /// The exact spoken words in place of the clean text.
    @Binding var showsSpoken: Bool
    /// Opens or closes the row. The newest is always open.
    var toggle: (() -> Void)?
    var fix: () -> Void

    @Environment(\.dynamicTypeSize) private var typeSize

    private var text: String { showsSpoken ? dictation.heard : dictation.text }
    private var isLarge: Bool { typeSize.isAccessibilitySize }

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.gap) {
            if let toggle {
                Button(action: toggle) { words }
                    .buttonStyle(.plain)
                    .accessibilityHint(isOpen ? "Hides what you can do with it" : "Shows the whole dictation")
            } else {
                words.accessibilityElement(children: .combine)
            }
            if isOpen { buttons.transition(.opacity) }
        }
        .padding(.vertical, Tokens.Space.optical)
    }

    private var words: some View {
        HStack(alignment: .firstTextBaseline, spacing: Tokens.Space.gap) {
            VStack(alignment: .leading, spacing: Tokens.Space.unit) {
                Text(text)
                    .font(.words)
                    .foregroundStyle(Palette.text)
                    .lineLimit(isOpen || isLarge ? nil : 2)
                    .contentTransition(.opacity)
                details
            }
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            if !isLarge { Text(dictation.time).font(.help.monospacedDigit()).foregroundStyle(Palette.muted) }
        }
        .contentShape(.rect)
    }

    private var details: some View {
        let rest = [showsSpoken ? Dictation.clock(dictation.seconds) : nil, isLarge ? dictation.time : nil]
            .compactMap(\.self).map { " · \($0)" }.joined()
        let place = dictation.delivered
            ? Text(dictation.place) : Text(said.notPasted).foregroundStyle(Palette.warning)
        return Text("\(place)\(rest)")
            .font(.help.monospacedDigit())
            .foregroundStyle(Palette.muted)
    }

    @ViewBuilder private var buttons: some View {
        if isLarge {
            VStack(spacing: Tokens.Space.small) { actions }
        } else {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: Tokens.Space.small) { actions }
                VStack(alignment: .leading, spacing: Tokens.Space.small) { actions }
            }
        }
    }

    @ViewBuilder private var actions: some View {
        CopyTextButton(text: text).buttonStyle(.mainInRow)
        Button(said.fixWord, action: fix).buttonStyle(.inRow)
        SpokenButton(isOn: $showsSpoken).buttonStyle(.inRow)
    }
}

/// Swaps the clean text for the exact words, and back.
struct SpokenButton: View {
    @Binding var isOn: Bool

    var body: some View {
        Button {
            withAnimation(Moves.change) { isOn.toggle() }
        } label: {
            if isOn { Label(said.whatYouSaid, systemImage: "checkmark") } else { Text(said.whatYouSaid) }
        }
        .accessibilityAddTraits(isOn ? .isSelected : [])
        .accessibilityHint(isOn ? "Shows the text Onset wrote" : "Shows your exact words")
    }
}
