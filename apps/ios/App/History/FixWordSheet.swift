import OnsetText
import SwiftUI

/// The user corrects the text, and Onset works out which word it has to learn.
struct FixWordSheet: View {
    let dictation: Dictation
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var edited = ""
    @State private var correction: Correction?
    @FocusState private var isEditing: Bool

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    TextField("Text", text: $edited, axis: .vertical)
                        .font(.title2.weight(.semibold))
                        .foregroundStyle(Palette.text)
                        .focused($isEditing)
                        .padding(16)
                        .background(Palette.panel, in: .rect(cornerRadius: Tokens.Size.cardRadius))
                    explanation
                        .font(.subheadline)
                        .foregroundStyle(Palette.muted)
                        .padding(.horizontal, 16)
                        .contentTransition(.opacity)
                        .animation(Moves.text, value: correction)
                }
                .padding(16)
                .frame(maxWidth: CardList<EmptyView>.widest)
                .frame(maxWidth: .infinity)
            }
            .background(Palette.canvas)
            .navigationTitle("Fix a word")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Remember", action: remember).disabled(correction == nil)
                }
            }
        }
        .presentationDetents([.medium, .large])
        .onAppear {
            edited = dictation.text
            isEditing = true
        }
        .onChange(of: edited) { correction = learnCorrection(inserted: dictation.text, edited: edited) }
    }

    @ViewBuilder private var explanation: some View {
        if let correction {
            Text("Onset will write \(Text(correction.term).fontWeight(.semibold).foregroundStyle(Palette.text)) when it hears “\(correction.heard)”. History stays unchanged.")
        } else if edited == dictation.text {
            Text("Correct the word Onset got wrong. It goes into Vocabulary for future dictations.")
        } else {
            Text("Change one word or name at a time.")
        }
    }

    private func remember() {
        guard let correction else { return }
        if model.attempt("Couldn’t save the word.", { try model.library.learn(correction) }) { dismiss() }
    }
}
