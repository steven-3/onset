import SwiftUI

/// The notes by day. Dictate in the tab bar makes a new one.
struct NotesScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @State private var days: [NoteDay] = []
    @State private var query = ""
    @State private var isSearching = false

    private var notes: Notes { model.library.notes }

    var body: some View {
        @Bindable var model = model
        NavigationStack(path: $model.notesPath) {
            page
                .navigationTitle("Notes")
                .toolbar {
                    if !notes.all.isEmpty {
                        ToolbarItem(placement: .topBarTrailing) {
                            Button("Search notes", systemImage: "magnifyingglass") { isSearching = true }
                        }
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
        if !notes.isLoaded {
            Palette.canvas.ignoresSafeArea()
        } else if notes.all.isEmpty {
            EmptyPage(symbol: "note.text", title: "No notes yet", message: "Tap Dictate and talk. Your words stay here.")
                .toastBar()
        } else {
            list
                .searchable(text: $query, isPresented: $isSearching, prompt: "Search notes")
                .overlay { if days.isEmpty { ContentUnavailableView.search(text: query) } }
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
                Button("Delete", systemImage: "trash", role: .destructive) { delete(note) }
            }
            .contextMenu {
                Button("Copy", systemImage: "doc.on.doc") { Clipboard.copy(note.text) }
                ShareLink(item: note.text)
                Divider()
                Button("Delete", systemImage: "trash", role: .destructive) { delete(note) }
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

/// The first line, then the time and how it goes on.
private struct NoteRow: View {
    let note: Note
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let time = note.created.formatted(date: .omitted, time: .shortened)
        VStack(alignment: .leading, spacing: 4) {
            Text(note.title).font(.body).foregroundStyle(Palette.text)
                .lineLimit(typeSize.isAccessibilitySize ? 4 : 2)
            Text(note.rest.isEmpty ? time : "\(time) · \(note.rest)")
                .font(.footnote.monospacedDigit()).foregroundStyle(Palette.muted)
                .lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
        }
        .multilineTextAlignment(.leading)
        .accessibilityElement(children: .combine)
    }
}
