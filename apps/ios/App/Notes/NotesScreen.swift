import SwiftUI

/// The notes by day. The button at the top makes a new one to type in, Dictate in the tab bar one to
/// talk into.
struct NotesScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @State private var days: [NoteDay] = []
    @State private var query = ""

    private var notes: Notes { model.library.notes }

    var body: some View {
        @Bindable var model = model
        NavigationStack(path: $model.notesPath) {
            page
                .tabTitle("Notes")
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("New note", systemImage: "square.and.pencil") { model.writeNote() }
                    }
                }
                .navigationDestination(for: UUID.self) { NoteScreen(id: $0) }
        }
        .onChange(of: notes.all, initial: true) { group(animated: notes.isLoaded) }
        .onChange(of: query) { group(animated: false) }
        // “Today” may be yesterday by now.
        .onChange(of: scenePhase) { if scenePhase == .active { group(animated: false) } }
    }

    @ViewBuilder private var page: some View {
        if notes.isLoaded, notes.all.allSatisfy(\.isBlank) {
            EmptyPage(
                symbol: "note.text", title: "No notes yet", message: "Tap Dictate and talk, or type one yourself."
            ) {
                Button("New note", systemImage: "square.and.pencil") { model.writeNote() }.buttonStyle(.inRow)
            }
            .toastBar()
        } else {
            // Also while the notes are still read: a list that comes later opens with a small title.
            list
                .searchable(
                    text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: Text("Search notes"))
                .overlay { if notes.isLoaded, days.isEmpty { ContentUnavailableView.search(text: query) } }
                .toastBar()
        }
    }

    private var list: some View {
        CardList {
            ForEach(days) { day in
                Section {
                    ForEach(day.notes) { row($0) }
                } header: {
                    CardTitle(day.title)
                }
            }
        }
    }

    private func row(_ note: Note) -> some View {
        NavigationLink(value: note.id) { NoteRow(note: note) }
            .swipeActions(edge: .trailing) {
                SwipeDelete { delete(note) }
            }
            .swipeActions(edge: .leading) {
                Button(said.copy, systemImage: "doc.on.doc") { Phone.copy(note.text) }.tint(Palette.swipeCopy)
            }
            .contextMenu {
                Button(said.copy, systemImage: "doc.on.doc") { Phone.copy(note.text) }
                ShareLink(item: note.text)
                Divider()
                Button(said.delete, systemImage: "trash", role: .destructive) { delete(note) }
            }
    }

    private func delete(_ note: Note) {
        withAnimation { model.delete(note) }
    }

    private func group(animated: Bool) {
        let next = NoteDay.group(notes.all, matching: query)
        guard next != days else { return }
        withAnimation(animated && !days.isEmpty ? .default : nil) { days = next }
    }
}

/// The first line with the time beside it, and how the note goes on.
private struct NoteRow: View {
    let note: Note
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let isLarge = typeSize.isAccessibilitySize
        let time = note.created.formatted(date: .omitted, time: .shortened)
        let rest = isLarge ? [time, note.rest].filter { !$0.isEmpty }.joined(separator: " · ") : note.rest
        HStack(alignment: .firstTextBaseline, spacing: Tokens.Space.gap) {
            VStack(alignment: .leading, spacing: Tokens.Space.unit) {
                Text(note.title).font(.words).foregroundStyle(Palette.text).lineLimit(isLarge ? 4 : 2)
                if !rest.isEmpty {
                    Text(rest).font(.help.monospacedDigit()).foregroundStyle(Palette.muted).lineLimit(isLarge ? 2 : 1)
                }
            }
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            if !isLarge { Text(time).font(.help.monospacedDigit()).foregroundStyle(Palette.muted) }
        }
        .padding(.vertical, Tokens.Space.optical)
        .accessibilityElement(children: .combine)
    }
}
