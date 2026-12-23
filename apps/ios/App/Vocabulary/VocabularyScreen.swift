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
                .tabTitle("Vocabulary")
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Add a word", systemImage: "plus") { model.editWord() }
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
                Button("Add a word", systemImage: "plus") { model.editWord() }.buttonStyle(.inRow)
            }
            .toastBar()
        } else {
            let found = found
            CardList {
                Section {
                    ForEach(found, id: \.id, content: row)
                }
            }
            .contentMargins(.top, Tokens.Space.row, for: .scrollContent)
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Find a word")
            .overlay { if found.isEmpty { ContentUnavailableView.search(text: query) } }
            .toastBar()
        }
    }

    private func row(_ term: Term) -> some View {
        Button { model.editWord(term) } label: {
            TwoLines(
                name: term.term,
                line: term.heardAs.isEmpty ? "" : "Heard as \(term.heardAs.joined(separator: ", "))")
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHint("Edits the word")
        .swipeActions(edge: .trailing) { SwipeDelete { delete(term) } }
        .contextMenu {
            Button("Edit", systemImage: "pencil") { model.editWord(term) }
            Button(said.delete, systemImage: "trash", role: .destructive) { delete(term) }
        }
    }

    private func delete(_ term: Term) {
        withAnimation { model.delete(term) }
    }
}
