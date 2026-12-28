import InflectCore
import SwiftUI

struct HistoryPage: View {
    @Environment(Store.self) private var store
    @State private var query = ""
    @State private var disclosure: Disclosure
    @State private var copied: HistoryId?
    @State private var hover: HistoryId?
    @State private var raw: Bool
    @State private var clearing = false
    @State var correcting = false
    @State private var heard = ""
    @State private var replacement = ""

    private var entries: [HistoryEntry] {
        query.isEmpty ? store.history : store.searchResults
    }
    private var hasOlder: Bool {
        query.isEmpty ? store.hasOlderHistory : store.searchHasOlder
    }
    enum Disclosure: Equatable {
        case newest, open(HistoryId), closed

        func shows(_ entry: HistoryEntry, newest: HistoryId?) -> Bool {
            switch self {
            case .newest: entry.id == newest && !entry.keptFromPasswordField
            case .open(let id): entry.id == id
            case .closed: false
            }
        }
    }

    private func select(_ value: Disclosure) {
        disclosure = value
        correcting = false
        raw = false
    }

    var body: some View {
        VStack(spacing: 0) {
            PageHeader("History") {
                if !store.history.isEmpty { SearchField(title: "Search history", query: $query, history: true) }
            }
            if let model = store.languageModelOffer { LanguageModelOffer(model: model).padding(.top, Space.inset).padding(.bottom, Space.card) }
            if store.history.isEmpty {
                if !store.settings.history.enabled {
                    EmptyPage(symbol: SectionName.history.symbol, title: CoreCopy.historyOff,
                              message: "Onset won’t save new dictations. Choose how long to keep them in Settings.") {
                        Button("Privacy settings") { store.tab = .privacy; store.section = .settings }.buttonStyle(.main)
                    }
                } else {
                    let target = store.settings.paste.pasteAtCursor ? "insert text" : "copy to the clipboard"
                    EmptyPage(symbol: SectionName.history.symbol, title: "No dictations yet",
                              message: store.dictationBlocker ?? "Hold \(store.settings.hotkey.display), speak, then release to \(target).") {
                        if store.paused {
                            Button("Resume") { store.togglePause() }.buttonStyle(.main)
                        } else if case .needsPermission(let kind) = store.status {
                            Button(store.permissionAction(kind)) { Task { await store.request(kind) } }.buttonStyle(.main)
                        } else if store.status == .noModel {
                            Button("Choose model") { store.modelKind = .speech; store.section = .models }.buttonStyle(.main)
                        } else {
                            Button("Run setup") { (NSApp.delegate as? Application)?.openSetup() }.buttonStyle(.main)
                        }
                    }
                }
            } else if entries.isEmpty {
                EmptyPage(symbol: "magnifyingglass", title: "Nothing found", message: "Try a different word or clear your search.") {
                    Button("Clear search") { query = "" }.buttonStyle(.main)
                }
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: Space.section) {
                        let groups = Dictionary(grouping: entries) { Calendar.current.startOfDay(for: $0.date) }
                        ForEach(groups.keys.sorted(by: >), id: \.self) { day in
                            let items = groups[day] ?? []
                            VStack(alignment: .leading, spacing: Space.small) {
                                Text(dayLabel(day)).groupName().padding(.leading, Space.unit)
                                LazyVStack(alignment: .leading, spacing: 0) {
                                    ForEach(items) { entry in
                                        if entry.id != items.first?.id { Rule(inset: Space.row + Space.card + GlassToken.historyIcon) }
                                        row(entry, open: disclosure.shows(entry, newest: entries.first?.id))
                                    }
                                }.card()
                            }
                        }
                        if hasOlder {
                            Button("Show older dictations") {
                                if query.isEmpty { store.showOlderHistory() } else { store.showOlderSearchResults() }
                            }.buttonStyle(.quiet).frame(maxWidth: .infinity)
                        }
                    }.padding(.top, Space.inset).padding(.bottom, Space.section)
                }.scrollerInMargin()
            }
        }
        .motion(entries.map(\.id))
        .motion(disclosure)
        .motion(store.languageModelOffer?.id)
        .confirmationDialog("Clear all dictations?", isPresented: $clearing) {
            Button("Clear history", systemImage: "trash", role: .destructive) {
                select(.newest)
                store.perform { try $0.clearHistory() }
            }
        }
        .task(id: query) { store.search(query) }
        .onDisappear { store.search("") }
        .onChange(of: query) { select(.newest) }
        .task(id: copied) {
            guard copied != nil else { return }
            try? await Task.sleep(for: .milliseconds(DesignTokens.DurationMs.confirmation))
            if !Task.isCancelled { copied = nil }
        }
    }

    private func dayLabel(_ day: Date) -> String {
        if Calendar.current.isDateInToday(day) { return "Today" }
        if Calendar.current.isDateInYesterday(day) { return "Yesterday" }
        return day.formatted(date: .abbreviated, time: .omitted)
    }
    private func row(_ entry: HistoryEntry, open: Bool) -> some View {
        HStack(alignment: .top, spacing: Space.card) {
            AppIcon(bundleId: entry.app?.bundleId, size: GlassToken.historyIcon)
            VStack(alignment: .leading, spacing: Space.unit) {
                if open {
                    Text(highlight(entry.finalText)).words().textSelection(.enabled)
                        .accessibilityHidden(entry.keptFromPasswordField)
                    Button { select(.closed) } label: { source(entry) }.buttonStyle(.bare)
                        .accessibilityHint("Collapse dictation")
                    detail(entry).padding(.top, Space.inset)
                } else {
                    Button { select(.open(entry.id)) } label: {
                        VStack(alignment: .leading, spacing: Space.unit) {
                            Text(entry.keptFromPasswordField ? "Show hidden words" : entry.finalText).words()
                                .lineLimit(2).multilineTextAlignment(.leading)
                            source(entry)
                        }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                    }.buttonStyle(.bare).accessibilityHint("Show the full dictation")
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
            let copies = !open && (hover == entry.id || copied == entry.id)
            Text(entry.time).font(Type.body).monospacedDigit().muted().fixedSize()
                .padding(.top, Type.entryLeading / 2)
                .opacity(copies ? 0 : 1)
                .overlay(alignment: .trailing) {
                    if !open { copyButton(entry).buttonStyle(.icon).revealed(copies).rowEnd() }
                }
                .motion(copies, curve: Motion.pointer)
        }.cardRow().contentShape(Rectangle())
            .onHover { inside in
                if inside { hover = entry.id } else if hover == entry.id { hover = nil }
            }
            .contextMenu { actions(entry) }
    }

    /// Where the words went and what wrote them, or that they went nowhere.
    private func source(_ entry: HistoryEntry) -> some View {
        let mode = store.modeName(entry.mode)
        let line = [entry.destinationName, mode].compactMap { $0 }.joined(separator: " · ")
        return HStack(spacing: Space.small) {
            if entry.status.label != nil {
                HistoryMark(entry: entry)
            } else {
                // An app rule that chose the mode is named in the tooltip.
                Text(line).muted().oneLine(store.styleOrigin(entry) ?? line)
            }
            if entry.keptFromPasswordField {
                Label("Password field", systemImage: "lock").fixedSize().muted()
                    .help("A password field was focused during this dictation")
            }
        }.font(Type.body)
    }

    private func copy(_ entry: HistoryEntry) {
        if copyText(entry.finalText, concealed: entry.keptFromPasswordField) { copied = entry.id }
        else { store.error = "Couldn’t copy the dictation. Try again." }
    }

    private func copyButton(_ entry: HistoryEntry) -> some View {
        let done = copied == entry.id
        let action = entry.keptFromPasswordField ? "Copy sensitive dictation" : "Copy dictation"
        return Button(done ? "Copied" : "Copy", systemImage: done ? "checkmark" : "doc.on.doc") { copy(entry) }
            .accessibilityLabel("\(done ? "Copied" : action) from \(entry.date.formatted())")
            .help(action)
    }

    @ViewBuilder private func actions(_ entry: HistoryEntry) -> some View {
        Button("Copy") { copy(entry) }
        Button("Delete dictation", systemImage: "trash", role: .destructive) {
            if disclosure.shows(entry, newest: entries.first?.id) { select(.newest) }
            store.deleteHistory(entry.id)
        }
        Button("Clear history…", systemImage: "trash", role: .destructive) { clearing = true }
    }

    @ViewBuilder private func detail(_ entry: HistoryEntry) -> some View {
        if correcting {
            VStack(alignment: .leading, spacing: Space.gap) {
                HStack(spacing: Space.gap) {
                    LineField("Words to replace", text: $heard).labeled("Words to replace")
                    LineField("Preferred spelling", text: $replacement).labeled("Preferred spelling")
                }
                Text("This spelling applies to future dictations.").font(Type.body).muted()
                HStack(spacing: Space.small) {
                    Button("Remember") {
                        store.remember(entry.id, heard: heard, replacement: replacement)
                        if store.error == nil { correcting = false }
                    }.buttonStyle(.main).keyboardShortcut(.defaultAction)
                        .disabled(heard.isEmpty || !entry.finalText.contains(heard) || replacement.isEmpty || heard == replacement)
                    Button("Cancel") { correcting = false }.keyboardShortcut(.cancelAction)
                }
            }
        } else {
            VStack(alignment: .leading, spacing: Space.gap) {
                HStack(spacing: Space.small) {
                    copyButton(entry).buttonStyle(.main)
                    Button("Fix a word", systemImage: "pencil") {
                        disclosure = .open(entry.id)
                        let match = store.vocabulary.first { word in word.heardAs.contains { entry.finalText.contains($0) } }
                        heard = match?.heardAs.first { entry.finalText.contains($0) } ?? ""
                        replacement = match?.term ?? ""
                        correcting = true
                    }
                    if !entry.rawText.isEmpty {
                        Button(raw ? "Hide what you said" : "What you said", systemImage: "text.alignleft") {
                            disclosure = .open(entry.id)
                            raw.toggle()
                        }
                    }
                    Menu { actions(entry) } label: { Label("More actions", systemImage: "ellipsis") }
                        .menuStyle(.button).menuIndicator(.hidden).buttonStyle(.icon).fixedSize().revealed(hover == entry.id)
                        .accessibilityLabel("More actions")
                }
                if raw { said(entry) }
            }
        }
    }

    private func said(_ entry: HistoryEntry) -> some View {
        VStack(alignment: .leading, spacing: Space.unit) {
            Text(entry.rawText).words().foregroundStyle(Onset.secondary).textSelection(.enabled)
                .accessibilityHidden(entry.keptFromPasswordField)
            HStack(spacing: Space.gap) {
                if let rewrite = entry.rewrite { Text(rewrite) }
                if entry.audioMs > 0 {
                    Text(Readout.clock(Int(entry.audioMs / 1000))).help("Recording duration")
                }
                if entry.status == .delivered, let latency = entry.timings.releaseToInsertMs {
                    Text("Delivered in \(Readout.latency(latency))").help("Time from release to delivery")
                }
            }.monospacedDigit().muted()
        }.font(Type.body)
    }

    private func highlight(_ string: String) -> AttributedString {
        var value = AttributedString(string)
        if correcting, !heard.isEmpty, let range = value.range(of: heard) { value[range].backgroundColor = Onset.pressed }
        return value
    }

    init(fix: Bool = false, query: String = "", disclosure: Disclosure = .newest, copied: HistoryId? = nil, raw: Bool = false) {
        _raw = State(initialValue: raw)
        _disclosure = State(initialValue: disclosure)
        _copied = State(initialValue: copied)
        _query = State(initialValue: query)
        _correcting = State(initialValue: fix)
        _heard = State(initialValue: fix ? "note secret" : "")
        _replacement = State(initialValue: fix ? "NoteSector" : "")
    }
}

struct HistoryMark: View {
    let entry: HistoryEntry
    private var status: HistoryStatus { entry.status }

    var body: some View {
        if let label = status.label {
            Label { Text(label) } icon: {
                Image(systemName: status == .cancelled ? "arrow.uturn.backward" : "tray.and.arrow.down").frame(width: Space.row)
            }
                .font(Type.body).foregroundStyle(Onset.warning).fixedSize()
                .help(entry.undeliveredReason ?? label)
        }
    }
}

extension HistoryEntry {
    var date: Date { Date(timeIntervalSince1970: TimeInterval(createdAt) / 1000) }
    /// Tabular figures pull the narrow space of the system's format together.
    var time: String { date.formatted(date: .omitted, time: .shortened).replacingOccurrences(of: "\u{202F}", with: " ") }
    /// A password field was focused at some point of the dictation, wherever its words went.
    /// History shows them only when its row is opened.
    var keptFromPasswordField: Bool { sensitive || status == .notPasted(.secureField) }

    /// Why the words never reached the app.
    var undeliveredReason: String? {
        switch status {
        case .delivered: nil
        case .notPasted(let reason): notPastedReason(reason: reason.record, blockedBy: blockedBy)
        case .cancelled: "The dictation was cancelled"
        }
    }

    /// The menu's row for this dictation, which never shows words kept from a password field.
    var recentText: String { keptFromPasswordField ? "Sensitive dictation" : finalText }
    var recentHelp: String {
        let detail = keptFromPasswordField ? "Open History to see words hidden for a password field" : finalText
        return [status.label, detail].compactMap { $0 }.joined(separator: ". ")
    }
    func recentAccessibilityLabel(time: String) -> String {
        let action = keptFromPasswordField ? "Sensitive dictation, \(time). Opens History." : "Copy \(finalText) from \(time)"
        return [status.label, action].compactMap { $0 }.joined(separator: ". ")
    }
}
