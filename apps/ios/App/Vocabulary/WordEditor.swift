import SwiftUI

struct WordEditor: View {
    @State var draft: WordDraft
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @FocusState private var focus: Focus?

    private enum Focus: Hashable { case word, mishearing(UUID) }

    var body: some View {
        NavigationStack {
            CardList {
                Section {
                    TextField("Preferred spelling", text: $draft.term, prompt: Text("Word or name"))
                        .font(.name)
                        .focused($focus, equals: .word)
                        .submitLabel(.next)
                        .onSubmit { focus = draft.mishearings.first.map { .mishearing($0.id) } }
                        .autocorrectionDisabled()
                } header: {
                    CardTitle("Preferred spelling")
                }
                Section {
                    ForEach($draft.mishearings) { $mishearing in
                        let number = (draft.mishearings.firstIndex { $0.id == mishearing.id } ?? 0) + 1
                        TextField("Mishearing \(number)", text: $mishearing.text)
                            .focused($focus, equals: .mishearing(mishearing.id))
                            .submitLabel(.done)
                            .autocorrectionDisabled()
                            .textInputAutocapitalization(.never)
                            .swipeActions(edge: .trailing) {
                                SwipeDelete { withAnimation { draft.mishearings.removeAll { $0.id == mishearing.id } } }
                            }
                    }
                    Button("Add another mishearing", systemImage: "plus") {
                        let next = WordDraft.Mishearing(text: "")
                        withAnimation { draft.mishearings.append(next) }
                        focus = .mishearing(next.id)
                    }
                } header: {
                    CardTitle("Heard as")
                } footer: {
                    Footnote("Onset writes the preferred spelling whenever it hears one of these.")
                }
                if !draft.isNew {
                    Section {
                        Button("Delete word", systemImage: "trash", role: .destructive) {
                            dismiss()
                            if let term = model.library.terms.first(where: { $0.id == draft.id }) {
                                withAnimation { model.delete(term) }
                            }
                        }
                        .foregroundStyle(Palette.danger)
                    }
                }
            }
            .navigationTitle(draft.isNew ? "Add a word" : "Edit word")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(draft.isNew ? "Add" : "Save", action: save).disabled(!draft.canSave)
                }
            }
        }
        .presentationDetents([.medium, .large])
        .onAppear { if draft.isNew { focus = .word } }
        .onChange(of: draft) { model.editing = draft }
    }

    private func save() {
        if model.attempt("Couldn’t save the word.", { try model.library.save(draft.saved) }) { dismiss() }
    }
}
