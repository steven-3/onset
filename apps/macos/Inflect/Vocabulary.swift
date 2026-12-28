import SwiftUI

struct VocabularyPage: View {
    @Environment(Store.self) private var store
    @State var query = ""
    @State private var editing: VocabEntry?
    @State private var removing: VocabEntry?
    @State private var hover: VocabId?

    private var filteredWords: [VocabEntry] {
        store.vocabulary.filter { query.isEmpty || ([$0.term] + $0.heardAs).contains { $0.localizedStandardContains(query) } }
    }
    private var add: some View {
        Button("Add a word", systemImage: "plus") { editing = VocabEntry(term: "", heardAs: [""]) }.buttonStyle(.main)
    }
    var body: some View {
        let words = filteredWords
        VStack(alignment: .leading, spacing: 0) {
            PageHeader("Vocabulary") {
                if !store.vocabulary.isEmpty { SearchField(title: "Find a word", query: $query); add }
            }
            if store.vocabulary.isEmpty {
                EmptyPage(symbol: SectionName.vocabulary.symbol, title: "Add your first word",
                          message: "Enter the spelling you want and how Onset hears it.") { add }
            } else if words.isEmpty {
                EmptyPage(symbol: "magnifyingglass", title: "Nothing found", message: "Try the spelling or how Onset heard it.") {
                    Button("Clear search") { query = "" }
                }
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: Space.gap) {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(words) { word in
                                if word.id != words.first?.id { Rule() }
                                row(word)
                            }
                        }.card()
                        HStack {
                            Text("\(words.count) word\(words.count == 1 ? "" : "s")")
                            Spacer()
                            Label("Stored on this Mac", systemImage: "lock")
                        }.muted()
                    }.padding(.top, Space.inset).padding(.bottom, Space.section)
                }.scrollerInMargin()
            }
        }
        .motion(words.map(\.id))
        .sheet(item: $editing) { word in
            WordEditor(word: word) { removing = word }
        }
        .sheet(item: $removing) { word in DeleteWord(word: word) }
    }

    private func row(_ word: VocabEntry) -> some View {
        let heard = word.heardAs.joined(separator: ", ")
        let over = hover == word.id
        return HStack(spacing: Space.small) {
            VStack(alignment: .leading, spacing: Space.unit) {
                HStack(spacing: Space.small) {
                    Text(word.term).font(Type.label.weight(DesignTokens.TypeWeight.medium)).lineLimit(2).help(word.term)
                    if word.source == .learned { Text(word.source.rawValue).pill().besideName() }
                }
                if !heard.isEmpty { Text("Heard as \(heard)").font(Type.body).muted().lineLimit(2).help(heard) }
            }.frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 0) {
                Button("Edit \(word.term)", systemImage: "pencil") { editing = word }
                Button("Delete \(word.term)", systemImage: "trash") { removing = word }
            }.buttonStyle(.icon).revealed(over).rowEnd()
        }.cardRow().background(over ? Onset.button : .clear).contentShape(Rectangle())
            .motion(over, curve: Motion.pointer)
            .onHover { hover = $0 ? word.id : nil }
            .onTapGesture(count: 2) { editing = word }
            .contextMenu {
                Button("Edit…") { editing = word }
                Button("Delete…", systemImage: "trash", role: .destructive) { removing = word }
            }
    }
}

struct WordEditor: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State var word: VocabEntry
    var remove: () -> Void
    private var existing: Bool { store.vocabulary.contains { $0.id == word.id } }
    private var cleaned: VocabEntry {
        var entry = word
        entry.term = entry.term.trimmingCharacters(in: .whitespacesAndNewlines)
        entry.heardAs = entry.heardAs.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
        return entry
    }
    var body: some View {
        SheetPage(existing ? "Edit word" : "Add a word") {
            LineField("Preferred spelling", text: $word.term).labeled("Preferred spelling")
            ScrollView {
                VStack(spacing: Space.gap) {
                    ForEach(word.heardAs.indices, id: \.self) { i in
                        HStack {
                            LineField("Mishearing \(i + 1)", text: Binding(
                                get: { word.heardAs.indices.contains(i) ? word.heardAs[i] : "" },
                                set: { word.heardAs[i] = $0 }
                            ))
                            Button("Remove mishearing \(i + 1)", systemImage: "minus.circle") { word.heardAs.remove(at: i) }
                                .buttonStyle(.icon).rowEnd().disabled(word.heardAs.count == 1)
                        }
                    }
                }
            }.scrollerInMargin(Space.menu)
                .frame(height: CGFloat(max(1, min(word.heardAs.count, 4))) * (LayoutSize.field + Space.gap) - Space.gap)
                .labeled("Heard as", group: true)
            Button("Add another mishearing", systemImage: "plus") { word.heardAs.append("") }.buttonStyle(.quiet).padding(.leading, -Space.gap)
            Text(existing ? "Onset will write \(word.term) whenever it hears \(word.heardAs.count == 2 ? "either phrase" : "a listed phrase")." :
                    "Use one field for each way Onset hears the word.")
                .muted().fixedSize(horizontal: false, vertical: true)
        } buttons: {
            if existing {
                Button("Delete word", systemImage: "trash", role: .destructive) { dismiss(); remove() }.buttonStyle(.quiet).padding(.leading, -Space.gap)
            }
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button(existing ? "Save" : "Add word") {
                if store.perform({ engine in
                    if existing { try engine.updateWord(cleaned) } else { try engine.createWord(cleaned) }
                }) { dismiss() }
            }.buttonStyle(.main).keyboardShortcut(.defaultAction).disabled(cleaned.term.isEmpty || cleaned.heardAs.isEmpty)
        }
    }
}

struct DeleteWord: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let word: VocabEntry
    var body: some View {
        SheetPage("Delete \(word.term)?") {
            let phrases = word.heardAs.map { "“\($0)”" }.formatted(.list(type: .and))
            Text("Onset will stop replacing \(phrases) with \(word.term). Past dictations will stay as they are.")
                .muted().fixedSize(horizontal: false, vertical: true)
        } buttons: {
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button("Delete word", systemImage: "trash", role: .destructive) {
                if store.perform({ try $0.deleteWord(word.id) }) { dismiss() }
            }
        }
    }
}
