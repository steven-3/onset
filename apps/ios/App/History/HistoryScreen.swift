import SwiftUI

struct HistoryScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @State private var days: [HistoryDay] = []
    @State private var query = ""
    @State private var isSearching = false
    /// The older row the user opened. The newest is always open.
    @State private var opened: UUID?
    @State private var spoken: UUID?

    var body: some View {
        @Bindable var model = model
        NavigationStack(path: $model.settingsPath) {
            page
                .navigationTitle("History")
                .toolbar {
                    ToolbarItemGroup(placement: .topBarTrailing) {
                        if !model.library.dictations.isEmpty {
                            Button("Search history", systemImage: "magnifyingglass") { isSearching = true }
                        }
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
        if !model.library.isLoaded {
            Palette.canvas.ignoresSafeArea()
        } else if model.library.dictations.isEmpty {
            empty.toastBar()
        } else {
            list
                .searchable(text: $query, isPresented: $isSearching, prompt: "Search history")
                .overlay { if days.isEmpty { NothingFound(query: query) } }
                .toastBar()
        }
    }

    @ViewBuilder private var empty: some View {
        if model.settings.saveHistory {
            EmptyPage(symbol: "clock", title: "No dictations yet", message: said.historyEmpty)
        } else {
            EmptyPage(symbol: "clock", title: said.historyOff, message: "Onset won’t save new dictations.") {
                Button { model.settings.saveHistory = true } label: {
                    CardButtonLabel(title: "Turn on History", symbol: "clock")
                }.buttonStyle(ShrinkStyle())
            }
        }
    }

    private var list: some View {
        CardList {
            ForEach(days) { day in
                let newest = day.dictations.first { $0.id == days.first?.dictations.first?.id }
                if let newest {
                    Section { row(newest, isOpen: true) } header: { CardTitle(day.title) }
                        .listSectionSpacing(12)
                }
                let others = day.dictations.dropFirst(newest == nil ? 0 : 1)
                if !others.isEmpty {
                    Section {
                        ForEach(others) { row($0, isOpen: opened == $0.id) }
                    } header: {
                        if newest == nil { CardTitle(day.title) }
                    }
                    .listSectionSpacing(20)
                }
            }
        }
    }

    private func row(_ dictation: Dictation, isOpen: Bool) -> some View {
        let showsSpoken = Binding { spoken == dictation.id } set: { spoken = $0 ? dictation.id : nil }
        let isNewest = dictation.id == days.first?.dictations.first?.id
        return DictationRow(
            dictation: dictation, isOpen: isOpen, showsSpoken: showsSpoken,
            toggle: isNewest ? nil : { withAnimation { opened = isOpen ? nil : dictation.id } },
            fix: { model.fixWord(in: dictation) })
            .swipeActions(edge: .trailing) {
                Button("Delete", systemImage: "trash", role: .destructive) { delete(dictation) }
            }
            .contextMenu {
                Button("Copy", systemImage: "doc.on.doc") { Clipboard.copy(shown(dictation)) }
                ShareLink(item: shown(dictation))
                Button(spoken == dictation.id ? "Cleaned" : "Original", systemImage: "arrow.left.arrow.right") {
                    withAnimation {
                        if !isNewest { opened = dictation.id }
                        spoken = spoken == dictation.id ? nil : dictation.id
                    }
                }
                Button("Fix a word", systemImage: "pencil") { model.fixWord(in: dictation) }
                Divider()
                Button("Delete", systemImage: "trash", role: .destructive) { delete(dictation) }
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

/// “No results for “kestrel””
struct NothingFound: View {
    let query: String

    var body: some View {
        EmptyPage(symbol: "magnifyingglass", title: "No results", message: "No results for “\(query)”")
    }
}
