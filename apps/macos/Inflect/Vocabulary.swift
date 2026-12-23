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
        Button("Add word", systemImage: "plus") { editing = VocabEntry(term: "", heardAs: [""]) }.action()
    }
    var body: some View {
        let words = filteredWords
        VStack(alignment: .leading, spacing: 0) {
            PageHeader(title: "Vocabulary") {
                if !store.vocabulary.isEmpty { SearchField(title: "Find a word", query: $query, width: WorkspaceSize.find); add }
            }
            if store.vocabulary.isEmpty {
                EmptyPage(symbol: "book", title: "Add your first word",
                          message: "Add a name or phrase, then enter the ways Onset hears it. You can also fix a word in History.") { add }
            } else if words.isEmpty {
                ContentUnavailableView.search(text: query).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                Text("Teach Onset how to spell words and names it often mishears.")
                    .font(Type.label).foregroundStyle(Onset.secondary).padding(.top, Space.menu)
                HStack(spacing: 0) {
                    Text("Write").frame(width: WorkspaceSize.word, alignment: .leading)
                    Text("When heard as").frame(maxWidth: .infinity, alignment: .leading)
                    Text("Source").frame(width: WorkspaceSize.source, alignment: .leading)
                }.captionLabel().frame(height: LayoutSize.control).padding(.top, Space.section)
                Rule()
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(words) { word in
                            HStack(spacing: 0) {
                                HStack {
                                    Text(word.term).font(Type.entry.weight(.semibold)).lineLimit(3).help(word.term)
                                    Spacer(minLength: Space.small)
                                    Image(systemName: "arrow.left").muted().accessibilityHidden(true)
                                }.padding(.trailing, Space.menu).frame(width: WorkspaceSize.word)
                                let aliases = word.heardAs.joined(separator: ", ")
                                Text(aliases).font(Type.label).foregroundStyle(Onset.secondary).padding(.trailing, Space.gap)
                                    .lineLimit(4).help(aliases).frame(maxWidth: .infinity, alignment: .leading)
                                HStack(spacing: Space.gap) {
                                    Text(word.source.rawValue).font(Type.small.weight(.medium))
                                        .foregroundStyle(word.source == .learned ? Onset.secondary : Onset.muted)
                                        .padding(.horizontal, Space.small).frame(height: LayoutSize.badge)
                                        .background(word.source == .learned ? Onset.hover : .clear, in: .rect(cornerRadius: Radius.badge))
                                    Spacer(minLength: 0)
                                    Button("Edit \(word.term)", systemImage: "pencil") { editing = word }
                                    Button("Delete \(word.term)", systemImage: "trash") { removing = word }
                                }.labelStyle(.iconOnly).buttonStyle(QuietButton()).font(Type.entry).frame(width: WorkspaceSize.source)
                            }.padding(.vertical, Space.inset).frame(minHeight: WorkspaceSize.wordHeight).contentShape(Rectangle())
                                .background(hover == word.id ? Onset.panel : .clear, in: .rect(cornerRadius: Radius.row))
                                .motion(hover == word.id, curve: Motion.pointer)
                                .onHover { hover = $0 ? word.id : nil }
                                .onTapGesture(count: 2) { editing = word }
                                .overlay(alignment: .bottom) { Rule() }
                        }
                        HStack {
                            Text("\(words.count) word\(words.count == 1 ? "" : "s")").font(Type.small)
                            Spacer()
                            Label("Stored on this Mac", systemImage: "lock")
                        }.muted().frame(height: MenuLayout.shortcut)
                    }
                }.scrollerInMargin()
            }
        }
        .motion(words.map(\.id))
        .sheet(item: $editing) { word in
            WordEditor(word: word) { removing = word }
        }
        .sheet(item: $removing) { word in DeleteWord(word: word) }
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
        VStack(alignment: .leading, spacing: EditorSize.gap) {
            HStack {
                Text(existing ? "Edit word" : "Add word").font(.system(size: TypeSize.section, weight: .bold))
                Spacer()
                if existing { Text(word.source.rawValue).pill() }
            }.frame(height: LayoutSize.target)
            TextField("Preferred spelling", text: $word.term).field().labeled("Preferred spelling")
            ScrollView {
                VStack(spacing: Space.gap) {
                    ForEach(word.heardAs.indices, id: \.self) { i in
                        HStack {
                            TextField("Mishearing \(i + 1)", text: Binding(
                                get: { word.heardAs.indices.contains(i) ? word.heardAs[i] : "" },
                                set: { word.heardAs[i] = $0 }
                            )).field().accessibilityLabel("Mishearing \(i + 1)")
                            Button("Remove mishearing \(i + 1)", systemImage: "minus.circle") { word.heardAs.remove(at: i) }
                                .labelStyle(.iconOnly).buttonStyle(QuietButton()).disabled(word.heardAs.count == 1).frame(width: LayoutSize.target)
                        }
                    }
                }
            }.scrollerInMargin().frame(height: CGFloat(max(1, min(word.heardAs.count, 4))) * (LayoutSize.field + Space.gap) - Space.gap).labeled("Heard as", group: true)
            Button("Add another mishearing", systemImage: "plus") { word.heardAs.append("") }.link()
            Text(existing ? "Onset will write \(word.term) whenever it hears \(word.heardAs.count == 2 ? "either phrase" : "a listed phrase")." :
                    "Add a word or phrase that Onset often gets wrong. Use the spelling you want in your final text.")
                .lineSpacing(Space.bar).muted().fixedSize(horizontal: false, vertical: true)
            Rule()
            HStack {
                if existing {
                    Button("Delete word", systemImage: "trash") { dismiss(); remove() }
                        .buttonStyle(QuietButton()).foregroundStyle(Onset.danger)
                } else { Label("On this Mac", systemImage: "lock").muted() }
                Spacer()
                Button("Cancel") { dismiss() }.buttonStyle(ActionButton()).keyboardShortcut(.cancelAction)
                Button(existing ? "Save" : "Add word") {
                    if store.perform({ engine in
                        if existing { try engine.updateWord(cleaned) } else { try engine.createWord(cleaned) }
                    }) { dismiss() }
                }.action().keyboardShortcut(.defaultAction).disabled(cleaned.term.isEmpty || cleaned.heardAs.isEmpty)
            }.frame(height: Space.page)
        }.padding(Space.section).frame(width: EditorSize.word).background(Onset.canvas)
    }
}

struct DeleteWord: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let word: VocabEntry
    var body: some View {
        VStack(alignment: .leading, spacing: EditorSize.gap) {
            Text("Delete \(word.term)?").font(.system(size: TypeSize.section, weight: .bold))
            let phrases = word.heardAs.map { "“\($0)”" }.formatted(.list(type: .and))
            Text("Onset will stop replacing \(phrases) with \(word.term). Past dictations will stay as they are.")
                .font(.system(size: TypeSize.label)).lineSpacing(Space.unit).muted().fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.buttonStyle(ActionButton()).keyboardShortcut(.cancelAction)
                Button("Delete word", role: .destructive) {
                    if store.perform({ try $0.deleteWord(word.id) }) { dismiss() }
                }.buttonStyle(ActionButton()).foregroundStyle(Onset.danger)
            }.frame(height: Space.page)
        }.padding(Space.section).frame(width: EditorSize.deletion).background(Onset.canvas)
    }
}
