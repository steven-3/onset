import OnsetText
import SwiftUI

struct VocabularyScreen: View {
    @Environment(AppModel.self) private var model
    @State private var query = ""

    private var found: [Term] {
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return model.library.terms }
        return model.library.terms.filter { term in
            ([term.term] + term.heardAs).contains { $0.localizedStandardContains(query) }
        }
    }

    var body: some View {
        @Bindable var model = model
        NavigationStack {
            page
                .navigationTitle("Vocabulary")
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Add word", systemImage: "plus") { model.editWord() }
                    }
                }
        }
        .sheet(item: $model.editing) { WordEditor(draft: $0) }
    }

    @ViewBuilder private var page: some View {
        if model.library.terms.isEmpty {
            EmptyPage(
                symbol: "character.book.closed", title: "Add your first word",
                message: "Add a name or phrase, then enter the ways Onset hears it. You can also fix a word in History."
            ) {
                Button { model.editWord() } label: { CardButtonLabel(title: "Add word", symbol: "plus") }
                    .buttonStyle(ShrinkStyle())
            }
            .toastBar()
        } else {
            let found = found
            CardList {
                Section {
                    Text("Teach Onset how to spell words and names it often mishears.")
                        .font(.subheadline)
                        .foregroundStyle(Palette.muted)
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 0, trailing: 20))
                }
                .listSectionSpacing(14)
                Section {
                    ForEach(found, id: \.id, content: row)
                }
            }
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Find a word")
            .overlay { if found.isEmpty { NothingFound(query: query) } }
            .toastBar()
        }
    }

    private func row(_ term: Term) -> some View {
        Button { model.editWord(term) } label: {
            VStack(alignment: .leading, spacing: 0) {
                Text(term.term).font(.body.weight(.medium)).foregroundStyle(Palette.text)
                if !term.heardAs.isEmpty {
                    Text("Heard as \(term.heardAs.joined(separator: ", "))")
                        .font(.subheadline).foregroundStyle(Palette.muted)
                }
            }
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHint("Edits the word")
        .swipeActions(edge: .trailing) {
            Button("Delete", systemImage: "trash", role: .destructive) { withAnimation { model.delete(term) } }
        }
    }
}
