import SwiftUI

struct HistoryScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @State private var days: [HistoryDay] = []
    @State private var query = ""
    /// The older row the user opened. The newest is always open.
    @State private var opened: UUID?
    @State private var spoken: UUID?

    var body: some View {
        @Bindable var model = model
        NavigationStack(path: $model.settingsPath) {
            page
                .navigationTitle("History")
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Settings", systemImage: "gearshape") { model.settingsPath = [.all] }
                    }
                }
                .navigationDestination(for: SettingsPage.self) { $0.screen }
        }
        .sheet(item: $model.fixing) { FixWordSheet(draft: $0) }
        // The Onset keyboard may have been used on another tab. The first look is the app's own.
        .task { if model.library.isLoaded { await model.library.refresh(keepDays: model.settings.keepDays) } }
        .onChange(of: model.library.dictations, initial: true) { group(animated: model.library.isLoaded) }
        .onChange(of: query) { group(animated: false) }
        // “Today” may be yesterday by now.
        .onChange(of: scenePhase) { if scenePhase == .active { group(animated: false) } }
    }

    @ViewBuilder private var page: some View {
        if model.library.isLoaded, model.library.dictations.isEmpty {
            empty.toastBar()
        } else {
            // Also while History is still read: a list that comes later opens with a small title.
            list
                .searchable(
                    text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: Text(said.searchHistory))
                .overlay { if model.library.isLoaded, days.isEmpty { ContentUnavailableView.search(text: query) } }
                .toastBar()
        }
    }

    @ViewBuilder private var empty: some View {
        if model.settings.saveHistory {
            EmptyPage(symbol: "clock", title: "No dictations yet", message: said.historyEmpty)
        } else {
            EmptyPage(symbol: "clock", title: said.historyOff, message: "Onset won’t save new dictations.") {
                Button("Turn on History") { model.settings.saveHistory = true }.buttonStyle(.mainInRow)
            }
        }
    }

    private var list: some View {
        CardList {
            ForEach(days) { day in
                Section {
                    ForEach(day.dictations, content: row)
                } header: {
                    CardTitle(day.title)
                }
            }
        }
    }

    private func row(_ dictation: Dictation) -> some View {
        let showsSpoken = Binding { spoken == dictation.id } set: { spoken = $0 ? dictation.id : nil }
        let isNewest = dictation.id == days.first?.dictations.first?.id
        let isOpen = isNewest || opened == dictation.id
        return DictationRow(
            dictation: dictation, isOpen: isOpen, showsSpoken: showsSpoken,
            toggle: isNewest ? nil : { withAnimation(Moves.change) { opened = isOpen ? nil : dictation.id } },
            fix: { model.fixWord(in: dictation) })
            .swipeActions(edge: .trailing) {
                Button(said.delete, systemImage: "trash", role: .destructive) { delete(dictation) }
            }
            .swipeActions(edge: .leading) {
                Button(said.copy, systemImage: "doc.on.doc") { Phone.copy(shown(dictation)) }.tint(Palette.muted)
            }
            .contextMenu {
                Button(said.copy, systemImage: "doc.on.doc") { Phone.copy(shown(dictation)) }
                ShareLink(item: shown(dictation))
                Button(said.fixWord, systemImage: "pencil") { model.fixWord(in: dictation) }
                Toggle(said.whatYouSaid, systemImage: "text.alignleft", isOn: Binding(get: { showsSpoken.wrappedValue }) { isOn in
                    withAnimation(Moves.change) {
                        if !isNewest { opened = dictation.id }
                        showsSpoken.wrappedValue = isOn
                    }
                })
                Divider()
                Button(said.delete, systemImage: "trash", role: .destructive) { delete(dictation) }
            }
    }

    private func shown(_ dictation: Dictation) -> String {
        spoken == dictation.id ? dictation.heard : dictation.text
    }

    private func delete(_ dictation: Dictation) {
        withAnimation { model.delete(dictation) }
    }

    private func group(animated: Bool) {
        let next = HistoryDay.group(model.library.dictations, matching: query)
        guard next != days else { return }
        withAnimation(animated && !days.isEmpty ? .default : nil) { days = next }
    }
}
