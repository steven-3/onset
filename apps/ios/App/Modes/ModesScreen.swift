import OnsetText
import SwiftUI

/// The ways to write, and what the chosen one makes of a sentence.
struct ModesScreen: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let chosen = model.settings.mode
        NavigationStack {
            CardList {
                Section {
                    ForEach(AppModes.all, id: \.id) { mode in
                        row(mode, isChosen: mode.id == chosen)
                    }
                }
                if let mode = AppModes.mode(chosen), let example = mode.example {
                    Section {
                        line("You say") { SaidSentence(mode: mode) }
                        VStack(alignment: .leading, spacing: Tokens.Space.gap) {
                            line("Onset writes") {
                                Text(example).contentTransition(.opacity).animation(Moves.change, value: example)
                            }
                            Button("Try it") { model.dictate() }.buttonStyle(.inRow)
                        }
                    } header: {
                        CardTitle("Example")
                    }
                }
                if AppModes.mode(chosen)?.rewrites == true { AppleRewriting() }
            }
            .contentMargins(.top, Tokens.Space.row, for: .scrollContent)
            .tabTitle("Modes")
        }
        .sensoryFeedback(.selection, trigger: chosen)
        .toastBar()
    }

    private func row(_ mode: ModeInfo, isChosen: Bool) -> some View {
        Button { choose(mode) } label: {
            HStack(spacing: Tokens.Space.gap) {
                TwoLines(name: mode.name, line: mode.summary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "checkmark").font(.name).foregroundStyle(Palette.text)
                    .opacity(isChosen ? 1 : 0)
                    .accessibilityHidden(true)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
        .contextMenu {
            Button("Try it", systemImage: "mic") {
                model.settings.mode = mode.id
                model.dictate()
            }
        }
    }

    private func line(_ title: String, @ViewBuilder words: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: Tokens.Space.unit) {
            Text(title).font(.help).foregroundStyle(Palette.muted)
            words().font(.words).foregroundStyle(Palette.text)
        }
        .accessibilityElement(children: .combine)
    }

    private func choose(_ mode: ModeInfo) {
        withAnimation(Moves.change) { model.settings.mode = mode.id }
    }
}

/// The example sentence with the words the mode leaves out struck through.
struct SaidSentence: View {
    let mode: ModeInfo?

    var body: some View {
        let words = SaidWord.compare(said: ModeSample.said, written: mode?.example ?? ModeSample.said)
        Text(sentence(words))
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentTransition(.opacity)
            .animation(Moves.change, value: words)
            .accessibilityLabel(ModeSample.said)
            .accessibilityValue(Self.spoken(words))
    }

    private func sentence(_ words: [SaidWord]) -> AttributedString {
        var sentence = AttributedString()
        for (index, word) in words.enumerated() {
            var part = AttributedString(word.text)
            if word.isDropped {
                part.strikethroughStyle = .single
                part.foregroundColor = Palette.muted
            }
            sentence += (index == 0 ? AttributedString() : AttributedString(" ")) + part
        }
        return sentence
    }

    private static func spoken(_ words: [SaidWord]) -> String {
        let dropped = words.filter(\.isDropped).map { $0.text.trimmingCharacters(in: .punctuationCharacters) }
        return dropped.isEmpty ? "" : "Leaves out \(dropped.formatted(.list(type: .and)))"
    }
}
