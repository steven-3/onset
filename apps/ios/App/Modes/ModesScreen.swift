import OnsetText
import SwiftUI

/// One sentence, and what each mode makes of it. The user chooses by the result.
struct ModesScreen: View {
    @Environment(AppModel.self) private var model
    @State private var path: [String] = []

    var body: some View {
        let chosen = model.settings.mode
        NavigationStack(path: $path) {
            CardList {
                Section {
                    VStack(alignment: .leading, spacing: 5) {
                        CardTitle("You say")
                        SaidSentence(mode: AppModes.mode(chosen))
                    }
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 0, trailing: 20))
                    .listRowSeparator(.hidden)
                }
                Section {
                    ForEach(AppModes.all, id: \.id) { mode in
                        row(mode, isChosen: mode.id == chosen)
                    }
                } header: {
                    CardTitle("Onset writes")
                }
            }
            .navigationTitle("Modes")
            .navigationDestination(for: String.self) { id in
                if let mode = AppModes.mode(id) { ModeScreen(mode: mode) }
            }
        }
        .sensoryFeedback(.selection, trigger: chosen)
        .toastBar()
    }

    private func row(_ mode: ModeInfo, isChosen: Bool) -> some View {
        Button { model.settings.mode = mode.id } label: {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(mode.name).font(.footnote.weight(.medium)).foregroundStyle(Palette.muted)
                    Text(mode.example ?? mode.summary).font(.body.weight(.medium)).foregroundStyle(Palette.text)
                }
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "checkmark").font(.body.weight(.semibold)).foregroundStyle(Palette.text)
                    .opacity(isChosen ? 1 : 0)
                    .accessibilityHidden(true)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .listRowBackground(isChosen ? Palette.selection : Palette.panel)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
        .accessibilityAction(named: "About \(mode.name)") { path = [mode.id] }
        .contextMenu {
            Button("Try it", systemImage: "mic") { tryOut(mode) }
            Button("About \(mode.name)", systemImage: "info.circle") { path = [mode.id] }
        }
    }

    private func tryOut(_ mode: ModeInfo) {
        model.settings.mode = mode.id
        model.dictate()
    }
}

/// The example sentence with the words the mode leaves out struck through.
struct SaidSentence: View {
    let mode: ModeInfo?

    var body: some View {
        let words = SaidWord.compare(said: ModeSample.said, written: mode?.example ?? ModeSample.said)
        Text(sentence(words))
            .scaledFont(24, line: 31, weight: .semibold, like: .title2)
            .foregroundStyle(Palette.text)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentTransition(.opacity)
            .animation(Moves.text, value: words)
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
