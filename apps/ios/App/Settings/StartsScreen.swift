import SwiftUI

/// How the last dictations in the keyboard began, for whoever wonders why one was slow.
struct StartsScreen: View {
    @State private var notes: [StartNote] = []

    var body: some View {
        CardList {
            Section {
                if notes.isEmpty { Text("No dictation in the keyboard yet").foregroundStyle(Palette.muted) }
                ForEach(notes.indices, id: \.self) { index in
                    let note = notes[index]
                    LabeledContent {
                        Text(note.time).foregroundStyle(Palette.muted).monospacedDigit()
                    } label: {
                        TwoLines(name: note.at.formatted(date: .abbreviated, time: .shortened), line: note.steps)
                    }
                }
            } footer: {
                Footnote("How long the last \(StartNotes.kept) dictations in the keyboard took to begin, in seconds after your tap. No words and no apps. This list stays on this iPhone.")
            }
        }
        .navigationTitle("Dictation starts")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                CopyTextButton(text: StartNotes.text(notes, build: AboutScreen.version)).disabled(notes.isEmpty)
            }
        }
        .task { notes = StartNotes(folder: .shared).all }
    }
}
