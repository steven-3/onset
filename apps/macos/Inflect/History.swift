import SwiftUI

struct HistoryPage: View {
    @Environment(Store.self) private var store
    @State private var query = ""
    @State private var disclosure: Disclosure
    @State private var copied: HistoryId?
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
            PageHeader(title: "History") {
                if !store.history.isEmpty { SearchField(title: "Search history", query: $query, history: true) }
            }
            if let model = store.languageModelOffer { LanguageModelOffer(model: model).padding(.bottom, Space.small) }
            if store.history.isEmpty {
                if !store.settings.history.enabled {
                    EmptyPage(symbol: "clock.arrow.circlepath", title: "History is off",
                              message: "Onset won’t save new dictations. Choose how long to keep them in Privacy & storage.") {
                        Button("Privacy & storage") { store.tab = .privacy; store.section = .settings }.action()
                    }
                } else {
                    let target = store.settings.paste.pasteAtCursor ? "insert text" : "copy to the clipboard"
                    EmptyPage(symbol: "clock.arrow.circlepath", title: "No dictations yet",
                              message: store.dictationBlocker ?? "Hold the shortcut, speak, then release to \(target). Your past dictations will appear here.") {
                        if store.paused {
                            Button("Resume") { store.togglePause() }.action()
                        } else if case .needsPermission(let kind) = store.status {
                            Button(store.permissionAction(kind)) { Task { await store.request(kind) } }.action()
                        } else if store.status == .noModel {
                            Button("Choose model") { store.modelKind = .speech; store.section = .models }.action()
                        } else {
                            HStack { Keycap(text: store.settings.hotkey.display); Text("Hold to talk") }
                        }
                    }
                }
            } else if entries.isEmpty {
                ContentUnavailableView.search(text: query).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        let groups = Dictionary(grouping: entries) { Calendar.current.startOfDay(for: $0.date) }
                        ForEach(groups.keys.sorted(by: >), id: \.self) { day in
                            let items = groups[day] ?? []
                            Text(dayLabel(day)).font(Type.label.weight(.semibold))
                                .foregroundStyle(Onset.secondary).accessibilityAddTraits(.isHeader)
                                .frame(maxWidth: .infinity, minHeight: WorkspaceSize.day, alignment: .leading)
                            ForEach(items) { entry in
                                row(entry, open: disclosure.shows(entry, newest: entries.first?.id))
                            }
                        }
                        if hasOlder {
                            Button("Show older dictations") {
                                if query.isEmpty { store.showOlderHistory() } else { store.showOlderSearchResults() }
                            }
                                .buttonStyle(QuietButton()).font(Type.small.weight(.medium))
                                .frame(maxWidth: .infinity, minHeight: LayoutSize.target)
                        }
                    }
                }.scrollerInMargin()
            }
        }
        .motion(entries.map(\.id))
        .motion(disclosure)
        .motion(store.languageModelOffer?.id)
        .confirmationDialog("Clear all dictations?", isPresented: $clearing) {
            Button("Clear history", role: .destructive) {
                select(.newest)
                store.perform { try $0.clearHistory() }
            }
        }
        .task(id: query) { store.search(query) }
        .onDisappear { store.search("") }
        .onChange(of: query) { select(.newest) }
        .task(id: copied) {
            guard copied != nil else { return }
            try? await Task.sleep(for: .seconds(1.5))
            if !Task.isCancelled { copied = nil }
        }
    }

    private func dayLabel(_ day: Date) -> String {
        if Calendar.current.isDateInToday(day) { return "Today" }
        if Calendar.current.isDateInYesterday(day) { return "Yesterday" }
        return day.formatted(date: .abbreviated, time: .omitted)
    }
    private func row(_ entry: HistoryEntry, open: Bool) -> some View {
        VStack(alignment: .leading, spacing: Space.inset) {
            HStack(alignment: .top, spacing: Space.tight) {
                Button { select(open ? .closed : .open(entry.id)) } label: {
                    VStack(alignment: .leading, spacing: Space.unit) {
                        metadata(entry)
                        if !open {
                            if entry.keptFromPasswordField {
                                HStack(spacing: Space.unit) {
                                    Text("Show hidden words")
                                    Image(systemName: "chevron.right").font(Type.small)
                                }.font(Type.label.weight(.medium)).frame(minHeight: LayoutSize.badge)
                            } else {
                                Text(entry.finalText).font(Type.entry).foregroundStyle(Onset.text)
                                    .lineLimit(2).lineSpacing(Space.bar).multilineTextAlignment(.leading)
                                    .frame(minHeight: LayoutSize.badge)
                            }
                        }
                    }.contentShape(Rectangle())
                }.buttonStyle(QuietButton())
                    .accessibilityHint(open ? "Collapse dictation" : "Show the full dictation")
                copyButton(entry)
                Menu { actions(entry) } label: {
                    Image(systemName: "ellipsis").frame(width: LayoutSize.target, height: LayoutSize.target)
                }.menuStyle(.button).menuIndicator(.hidden).buttonStyle(QuietButton()).accessibilityLabel("More actions")
            }
            if open { detail(entry) }
        }.padding(.vertical, Space.gap).padding(.horizontal, Space.row)
            .selectionFill(open)
            .contextMenu { actions(entry) }
    }

    private func metadata(_ entry: HistoryEntry) -> some View {
        let mode = store.modeName(entry.mode)
        return HStack(spacing: Space.inset) {
            Text(entry.date, style: .time).fixedSize().muted()
            if let app = entry.destinationName {
                Text(app).fontWeight(.medium).oneLine(app)
            }
            // A dictation an app rule wrote shows its style here, and the rule in the tooltip.
            Text(mode).oneLine(store.styleOrigin(entry) ?? mode).muted()
            if entry.keptFromPasswordField {
                Label("Password field", systemImage: "lock").fixedSize().muted()
                    .help("A password field was focused during this dictation")
            }
            Spacer(minLength: Space.small)
            HistoryMark(status: entry.status).padding(.trailing, Space.gap)
        }.font(Type.body).lineLimit(1).frame(minHeight: LayoutSize.target)
    }

    private func copy(_ entry: HistoryEntry) {
        if copyText(entry.finalText, concealed: entry.keptFromPasswordField) { copied = entry.id }
        else { store.error = "Couldn’t copy the dictation. Try again." }
    }

    private func copyButton(_ entry: HistoryEntry) -> some View {
        let done = copied == entry.id
        let action = entry.keptFromPasswordField ? "Copy sensitive dictation" : "Copy dictation"
        return Button { copy(entry) } label: {
            Label(done ? "Copied" : "Copy", systemImage: done ? "checkmark" : "doc.on.doc")
                .font(Type.body.weight(.medium)).foregroundStyle(done ? Onset.accent : Onset.secondary)
                .frame(width: LayoutSize.key)
        }.buttonStyle(QuietButton()).fixedSize()
            .accessibilityLabel("\(done ? "Copied" : action) from \(entry.date.formatted())")
            .help(action)
    }

    @ViewBuilder private func actions(_ entry: HistoryEntry) -> some View {
        Button("Copy") { copy(entry) }
        Button("Delete dictation", role: .destructive) {
            if disclosure.shows(entry, newest: entries.first?.id) { select(.newest) }
            store.deleteHistory(entry.id)
        }
        Button("Clear history…", role: .destructive) { clearing = true }
    }

    private func detail(_ entry: HistoryEntry) -> some View {
        VStack(alignment: .leading, spacing: Space.inset) {
            Text(highlight(entry.finalText)).font(Type.intro)
                .lineSpacing(Space.unit).frame(minHeight: Space.section).textSelection(.enabled)
                .accessibilityHidden(entry.keptFromPasswordField)
            if correcting {
                Rule()
                HStack {
                    Text("Replace").fontWeight(.semibold)
                    TextField("Words to replace", text: $heard).accessibilityLabel("Words to replace").field().frame(width: EditorSize.correction)
                    Text("with").fontWeight(.semibold)
                    TextField("Preferred spelling", text: $replacement).accessibilityLabel("Preferred spelling").field()
                }.frame(height: EditorSize.correctionRow)
                Text("Remember this spelling in Vocabulary").fontWeight(.medium).frame(height: LayoutSize.target)
                HStack {
                    Text("Applies to future dictations. History stays unchanged.").muted()
                    Spacer()
                    Button("Cancel") { correcting = false }.buttonStyle(ActionButton()).keyboardShortcut(.cancelAction)
                    Button("Remember") {
                        store.remember(entry.id, heard: heard, replacement: replacement)
                        if store.error == nil { correcting = false }
                    }.action().keyboardShortcut(.defaultAction)
                        .disabled(heard.isEmpty || !entry.finalText.contains(heard) || replacement.isEmpty || heard == replacement)
                }
            } else {
                HStack(spacing: Space.menu) {
                    if let signal = store.signal, signal.id == entry.id, !signal.levels.isEmpty {
                        SignalTrace(levels: signal.levels).frame(width: 82, height: Space.row)
                    }
                    if entry.audioMs > 0 {
                        Text(Readout.duration(entry.audioMs)).muted().fixedSize().help("Recording duration")
                    }
                    if entry.status == .delivered, let latency = entry.timings.releaseToInsertMs {
                        Text("Delivered in \(Readout.latency(latency))").muted().fixedSize().help("Time from release to delivery")
                    }
                    Spacer()
                    Button("Fix a word", systemImage: "pencil") {
                        disclosure = .open(entry.id)
                        let match = store.vocabulary.first { word in word.heardAs.contains { entry.finalText.contains($0) } }
                        heard = match?.heardAs.first { entry.finalText.contains($0) } ?? ""
                        replacement = match?.term ?? ""
                        correcting = true
                    }
                    if !entry.rawText.isEmpty {
                        Button(raw ? "Hide raw" : "Show raw", systemImage: raw ? "chevron.up" : "chevron.down") {
                            disclosure = .open(entry.id)
                            raw.toggle()
                        }
                    }
                }.buttonStyle(QuietButton()).font(Type.small.weight(.medium)).frame(minHeight: LayoutSize.target)
                if raw {
                    Rule()
                    Text(entry.rawText).font(Type.label).muted().textSelection(.enabled)
                        .accessibilityHidden(entry.keptFromPasswordField)
                    if let rewrite = entry.rewrite { Text(rewrite).font(Type.small).muted() }
                }
            }
        }
    }
    private func highlight(_ string: String) -> AttributedString {
        var value = AttributedString(string)
        if correcting, !heard.isEmpty, let range = value.range(of: heard) { value[range].backgroundColor = Onset.canvas }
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
    let status: HistoryStatus

    var body: some View {
        if let label = status.label {
            Label(label, systemImage: status == .cancelled ? "arrow.uturn.backward" : "tray.and.arrow.down")
                .font(Type.caption).foregroundStyle(Onset.accent).fixedSize()
                .help(status.reason ?? label)
        }
    }
}

extension HistoryEntry {
    var date: Date { Date(timeIntervalSince1970: TimeInterval(createdAt) / 1000) }
    /// A password field was focused at some point of the dictation, wherever its words went.
    /// History shows them only when its row is opened.
    var keptFromPasswordField: Bool { sensitive || status == .notPasted(.secureField) }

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
