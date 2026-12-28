import SwiftUI

// Only the proof sheets have fixed canvases. Their contents are the production views.
extension SnapshotRenderer {
    static func boards(to folder: URL) throws {
        let fixtures = try RenderFixtures(in: folder)
        let normal = try fixtures.store(.typical)
        func board(_ name: String, _ width: CGFloat, _ height: CGFloat, store: Store,
                   paired: Bool = true, @ViewBuilder _ content: () -> some View) throws {
            let size = CGSize(width: width, height: height)
            let view = ZStack { Onset.desktop; content() }.onset(store).environment(\.appearsActive, true)
            if paired {
                try writePair(to: folder, name: "v3-" + name, size: size) { view }
            } else {
                try write(to: folder, name: "v3-" + name, size: size, scheme: .dark) { view }
            }
        }
        func menu() -> some View { MenuPopover(open: { _ in }, setup: {}, demo: {}) }
        try board("popover", 440, 526, store: normal) { menu() }
        try board("popover-fresh", 440, 394, store: fixtures.store(.noModel)) { menu() }
        try board("popover-permission", 440, 414, store: fixtures.store(.microphone)) { menu() }
        let updatable = try fixtures.store(.typical)
        updatable.engine.observer?(.updateStateChanged(.ready(StagedUpdate(
            channel: .nightly, version: "0.2.0-nightly.20261221", build: 1, commit: "", notesUrl: "", assetPath: "", size: 0, sha256: ""))))
        try board("popover-update", 440, 600, store: updatable) { menu() }
        let denied = try fixtures.store(.microphone)
        let needsModel = try fixtures.store(.noModel)
        try board("popover-accents", 1272, 582, store: normal, paired: false) {
            HStack(spacing: Space.page) {
                menu()
                menu().environment(denied)
                menu().environment(needsModel)
            }
        }
        try board("recording", 1140, 872, store: normal) {
            StripExamples(store: normal, sample: fixtures.sample, annotated: true)
        }
        if let word = normal.vocabulary.first(where: { $0.term == "SwiftUI" }) {
            try board("remembered", 478, 160, store: normal) { RememberedView(term: word.term) }
        }
        if let model = normal.catalog.first(where: { $0.kind == .speech && $0.id != normal.activeModel?.id }) {
            normal.engine.observer?(.downloadProgress(DownloadProgress(modelId: model.id,
                downloadedBytes: model.sizeBytes * 62 / 100, totalBytes: model.sizeBytes, phase: .downloading)))
        }
        for section in SectionName.allCases {
            normal.section = section
            try board(section.rawValue.lowercased(), 1200, 820, store: normal) { Workspace().windowProof() }
        }
        let steps: [(String, SetupStep, Scenario)] = [
            ("1-welcome", .welcome, .fresh), ("2a-microphone", .access, .fresh),
            ("2b-accessibility", .access, .accessibility), ("2c-input-monitoring", .access, .monitoring),
            ("2d-allowed", .access, .typical), ("3-model", .model, .noModel), ("4-test", .test, .typical)
        ]
        for (name, step, scenario) in steps {
            let store = try fixtures.store(scenario)
            if step == .test, let entry = store.history.first { store.engine.observer?(.dictationFinished(entry)) }
            try board("setup-" + name + "-dark", 728, 612, store: store, paired: false) {
                Setup(step: step, text: store.lastEntry?.finalText ?? "", finish: {}).windowSurface()
            }
        }
        try board("components", 1440, 820, store: fixtures.store(.downloading)) { ControlExamples() }
        try board("parts", 1440, 860, store: normal) { PartExamples() }
    }
}

struct StripExamples: View {
    let store: Store
    let sample: CaptureSample?
    var annotated = false

    var body: some View {
        let mode = store.modeName(store.settings.mode)
        let destination = store.history.lazy.compactMap(\.destinationName).first
        let examples: [(String, PillState, String)] = [
            ("Idle hint", .hint(store.settings.hotkey.display, store.pickedName, .hold), "After setup or shortcut change."),
            ("Listening", .listening(.hold, mode), "Release to insert. Esc cancels."),
            ("Hands-free", .listening(.handsFree, mode), "Stop inserts. Cancel discards."),
            ("Processing", .working(CoreCopy.statusTranscribing), "Show the current stage."),
            ("Done", .inserted(.app(destination)), "Name the app when available."),
            ("Clipboard", .inserted(.clipboard), "Confirm where the text went."),
            ("Permission", .permission(.microphone), "Link to the blocked permission."),
            ("Missing model", .noModel, "Open the speech model list."),
            ("Failed", .error("Microphone disconnected. Choose another input in Settings."), "Hover for the full error.")
        ]
        if annotated {
            VStack(alignment: .leading, spacing: 0) {
                Text("Onset recording bar").groupName()
                HStack {
                    Text("Dictation feedback").font(Type.page)
                    Spacer()
                    Text("Up to 544 × 64 pt below the menu bar").font(Type.body).foregroundStyle(Onset.secondary)
                }.frame(height: ProofSize.stripHeader)
                ForEach(examples.indices, id: \.self) { i in
                    let example = examples[i]
                    HStack(spacing: 0) {
                        Text(String(format: "%02d", i + 1)).font(Type.body).muted().frame(width: ProofSize.index, alignment: .leading)
                        Text(example.0).font(Type.label.weight(.medium)).frame(width: ProofSize.label, alignment: .leading)
                        BarPicture(example.1, words: sample?.rawText ?? "").floating
                        Spacer()
                        Text(example.2).foregroundStyle(Onset.secondary).frame(width: ProofSize.note, alignment: .leading)
                    }.frame(height: ProofSize.stripRow)
                }
            }.padding(.horizontal, Space.group).offset(y: -Space.inset)
        } else {
            let states = examples.map(\.1) + [.working(CoreCopy.statusRewriting), .working(CoreCopy.statusInserting), .working(CoreCopy.statusCopying),
                .permission(.accessibility), .permission(.inputMonitoring), .error(Scenario.engineError), .inserted(.app(nil)),
                .learned(LearnedWord(entryId: "", term: "Kaitlyn", heard: "Katelyn", created: true))]
            HStack(alignment: .top, spacing: Space.page) {
                ForEach(0..<2, id: \.self) { column in
                    VStack(spacing: Space.menu) {
                        ForEach(states.indices.filter { $0 % 2 == column }, id: \.self) { index in
                            BarPicture(states[index], words: sample?.rawText ?? "").floating
                        }
                    }
                }
            }
        }
    }
}


extension View {
    /// The window as macOS draws it, for a picture.
    func windowProof(_ size: CGSize = LayoutSize.window) -> some View {
        frame(width: size.width, height: size.height)
            .overlay(alignment: .topLeading) {
                HStack(spacing: ProofSize.windowButtonGap) {
                    ForEach([Onset.close, Onset.minimize, Onset.zoom], id: \.self) { color in
                        Circle().fill(color).frame(width: ProofSize.windowButton, height: ProofSize.windowButton)
                    }
                }.padding(ProofSize.windowButtons)
            }
            .windowSurface()
            .overlay { SurfaceEdge(shape: RoundedRectangle(cornerRadius: Radius.window), color: Onset.rim) }
    }
}

/// Every control in every state.
private struct ControlExamples: View {
    @Environment(Store.self) private var store
    private enum Segment: String, CaseIterable { case cursor = "At the cursor", clipboard = "Copy" }

    private func row(_ title: String, @ViewBuilder content: @escaping (Interaction) -> some View) -> some View {
        HStack(spacing: 0) {
            Text(title).font(Type.label).frame(width: ProofSize.rowName, alignment: .leading)
            ForEach(Interaction.allCases, id: \.self) { state in
                content(state).disabled(state == .disabled).environment(\.previewInteraction, state)
                    .frame(width: ProofSize.column, alignment: .leading)
            }
        }.frame(height: ProofSize.controlRow).overlay(alignment: .top) { Rule() }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PageHeader("Controls")
            HStack(spacing: 0) {
                ForEach(Interaction.allCases, id: \.self) { state in
                    Text(state.rawValue).groupName().frame(width: ProofSize.column, alignment: .leading)
                }
            }.padding(.leading, ProofSize.rowName).frame(height: ProofSize.controlHeader)
            row("Main button") { _ in Button("Copy", systemImage: "square.on.square") {}.buttonStyle(.main) }
            row("Other button") { _ in Button("Fix a word", systemImage: "pencil") {} }
            row("Delete") { _ in Button("Delete word", role: .destructive) {} }
            row("Quiet button") { _ in Button("Manage storage") {}.buttonStyle(.quiet) }
            row("Symbol") { _ in Button("Edit", systemImage: "pencil") {}.buttonStyle(.icon) }
            row("Link") { _ in Button("Open Releases ↗") {}.buttonStyle(.textLink) }
            row("Menu button") { _ in
                MenuButton("Microphone", value: "Studio Microphone") { Text("Studio Microphone") }.fixedSize()
            }
            row("Switch") { state in Toggle("Play sounds", isOn: .constant(state == .active || state == .focus)) }
            row("Segmented control") { state in
                Segments(items: Segment.allCases, selection: .constant(state == .active ? .clipboard : .cursor), label: "Put the text")
            }
            row("Field") { state in
                LineField("Name", text: .constant(state == .active ? "SwiftUI" : ""), example: "https://huggingface.co/…").frame(width: LayoutSize.search)
            }
            row("Search field") { state in
                SearchField(title: "Search", query: .constant(state == .active ? "SwiftUI" : ""))
            }
            Spacer()
        }.padding(.horizontal, Space.setup).background(Onset.canvas)
    }
}

/// The parts a page is built from.
private struct PartExamples: View {
    @Environment(Store.self) private var store
    private enum Tab: String, CaseIterable { case general = "General", privacy = "Privacy", about = "About" }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PageHeader("Parts") {
                Segments(items: Tab.allCases, selection: .constant(.general), label: "Page")
            }
            HStack(alignment: .top, spacing: Space.setup) {
                VStack(alignment: .leading, spacing: Space.section) {
                    Notice("arrow.down.circle", "Professional needs a language model.", dismiss: ("Dismiss", {})) {
                        Button("Download 1.1 GB") {}
                    } more: {
                        ProgressView(value: 0.62).progressViewStyle(OnsetProgress())
                    }
                    Notice("exclamationmark.triangle", "Onset cannot hear you.", tint: Onset.warning) {
                        Button("Open System Settings") {}
                    }
                    CardGroup("Dictation") {
                        SettingRow("Shortcut", help: "Hold it, talk, then let go.") { Keycap(text: store.settings.hotkey.display) }
                        Rule()
                        SettingRow("Microphone") { MenuButton("Microphone", value: "Studio Microphone") { Text("Studio Microphone") } }
                        Rule()
                        SettingRow("Match the app I’m in", help: "A help line can be long. Then it wraps before it reaches the control, and the row grows with it as far as it needs to.") {
                            Toggle("Match the app", isOn: .constant(true))
                        }
                    }
                }
                VStack(alignment: .leading, spacing: Space.section) {
                    CardGroup("App icons") {
                        ForEach(["com.apple.Notes", "com.apple.mail", nil], id: \.self) { app in
                            if app != "com.apple.Notes" { Rule() }
                            HStack(alignment: .top, spacing: Space.card) {
                                AppIcon(bundleId: app)
                                VStack(alignment: .leading, spacing: Space.unit) {
                                    Text("Send the launch checklist to the team before Thursday.").words()
                                    Text(app ?? "An app the system does not know").font(Type.body).muted()
                                }
                            }.cardRow()
                        }
                    }
                    Card {
                        HStack(spacing: Space.section) {
                            ForEach([("Ready", Onset.success), ("Listening", Onset.recording), ("Needs access", Onset.warning)], id: \.0) { word, color in
                                HStack(spacing: Space.small) { StatusDot(color: color); Text(word).font(Type.control) }
                            }
                            Text("Nightly").pill()
                        }.cardRow()
                    }
                    EmptyPage(symbol: SectionName.history.symbol, title: "No dictations yet",
                              message: "Hold your shortcut and talk. What you say is kept here.") {
                        Button("Choose model") {}.buttonStyle(.main)
                    }
                }
            }.padding(.top, Space.inset)
            Spacer()
        }.padding(.horizontal, Space.setup).background(Onset.canvas)
    }
}

// Proof sheet geometry is independent of the native control sizes.
private enum ProofSize {
    static let stripHeader: CGFloat = 66, index: CGFloat = 39, label: CGFloat = 223
    static let note: CGFloat = 218, stripRow: CGFloat = 81, rowName: CGFloat = 170
    static let column: CGFloat = 238, controlRow: CGFloat = 58, controlHeader: CGFloat = 52
    static let windowButton: CGFloat = Space.gap, windowButtonGap: CGFloat = Space.small, windowButtons: CGFloat = Space.large
}
