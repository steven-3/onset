import OnsetText
import SwiftUI

/// One mode: what it does, its example, and a way to try it.
struct ModeScreen: View {
    let mode: ModeInfo
    @Environment(AppModel.self) private var model

    var body: some View {
        CardList {
            Section {
                VStack(alignment: .leading, spacing: 14) {
                    Text(mode.summary).font(.body).foregroundStyle(Palette.muted)
                    SaidSentence(mode: mode)
                }
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 0, trailing: 20))
            }
            if let example = mode.example {
                Section {
                    Text(example).font(.title2.weight(.semibold)).padding(.vertical, 4)
                } header: {
                    CardTitle("Onset writes")
                }
            }
            Section {
                Button {
                    model.settings.mode = mode.id
                    model.dictate()
                } label: {
                    Label("Try it", systemImage: "mic")
                }
                if model.settings.mode == mode.id {
                    Label("Used for new dictations", systemImage: "checkmark").foregroundStyle(Palette.muted)
                } else {
                    Button { model.settings.mode = mode.id } label: {
                        Label("Use \(mode.name)", systemImage: "checkmark")
                    }
                }
            }
            if mode.rewrites { AppleRewriting() }
        }
        .buttonStyle(.plain)
        .navigationTitle(mode.name)
        .navigationBarTitleDisplayMode(.large)
    }
}
