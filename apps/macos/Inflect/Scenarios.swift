import InflectCore
import SwiftUI

enum Scenario: String, CaseIterable {
    case fresh, typical, worst
    case noModel = "no-model", downloading, failed
    /// A speech model, and no language model for Prompt and Professional.
    case rulesOnly = "no-language-model"
    case microphone, accessibility, monitoring = "input-monitoring", rejected, engine

    static let engineError = "Could not open the audio input. The selected microphone was disconnected while recording. Choose another input in Settings."
    var downloadingModel: Bool { self == .downloading || self == .failed }

    func store(defaults: Settings, catalog: [ModelSpec], sample: CaptureSample?) throws -> Store {
        let client = MockEngineClient(isDemo: false)
        client.settings = defaults
        client.catalog = catalog
        client.installed = []
        if self == .fresh {
            client.permissions = [:]
            client.entries = []
            client.vocabulary = []
            client.status = .needsPermission(.microphone)
        } else if self == .noModel || downloadingModel {
            client.status = .noModel
        } else {
            if self == .worst { try stress(client) }
            if self == .typical {
                client.settings.modes.append(Mode(name: "Meeting notes", kind: .custom(instructions: "List the decisions and owners.")))
            }
            if self == .rejected {
                let preset = ProviderPreset.openai
                client.settings.providers = [ProviderConfig(id: preset.id, name: preset.rawValue,
                    kind: .openAiCompatible(baseUrl: preset.endpoint, model: preset.defaultModel, key: "sample"))]
            }
            for kind in ModelKind.allCases where !(self == .rulesOnly && kind == .llm) {
                if let item = client.catalog.first(where: { $0.kind == kind }) {
                    client.install(item)
                    if kind == .speech { client.settings.speechModel = item.id }
                }
            }
            if self == .monitoring {
                client.settings.paste.pasteAtCursor = false
                client.permissions[.accessibility] = .denied
                client.permissions[.inputMonitoring] = .denied
                client.status = .needsPermission(.inputMonitoring)
            }
            if self == .microphone || self == .accessibility {
                let missing: PermissionKind = self == .microphone ? .microphone : .accessibility
                client.permissions[missing] = .denied
                if missing == .microphone { client.microphones = [] }
                client.status = .needsPermission(missing)
            }
        }
        if let sample, !client.entries.isEmpty, self != .worst {
            client.entries[0].audioMs = sample.audioMs
            client.entries[0].app = sample.source?.isSecureField == true ? nil : sample.source
            if let text = sample.text { client.entries[0].finalText = text }
            if let raw = sample.rawText { client.entries[0].rawText = raw }
            client.entries[0].timings.releaseToInsertMs = sample.latency
        }
        let store = Store(client)
        if let entry = store.history.first, let sample, self != .worst {
            store.signal = TakeSignal(id: entry.id, levels: sample.levels)
        }
        if downloadingModel, let model = catalog.first(where: { $0.kind == .speech && $0.recommended }) {
            let phase: DownloadPhase = self == .failed
                ? .failed(message: "There isn’t enough free space on this Mac. Free up 528 MB and try again.") : .downloading
            client.observer?(.downloadProgress(DownloadProgress(modelId: model.id,
                downloadedBytes: model.sizeBytes * 62 / 100, totalBytes: model.sizeBytes, phase: phase)))
        }
        if self == .engine { client.observer?(.error(Self.engineError)) }
        return store
    }

    private func stress(_ client: MockEngineClient) throws {
        for i in client.catalog.indices {
            client.catalog[i].name += " • Northwind International Research & Development / 会議の文字起こし-2026-12-01-Q8_0.gguf"
        }
        client.microphones = [AudioDevice(id: "studio", name: "Aleksandra Wiśniewska-Kowalczyk’s Conference Room Audio Interface (USB-C, 48 kHz)", isDefault: true)]
        client.settings.hotkey = try parseHotkeyBinding(input: "Control+Option+Shift+Command+Space")
        let provider = ProviderConfig(id: "custom", name: "Northwind Industries International Research and Development — Asia Pacific • 東京 🗾",
            kind: .openAiCompatible(baseUrl: "https://research.region.example.com/v1",
                                    model: "northwind/research-multilingual-70b-instruct-Q8_0", key: "sample"))
        client.settings.providers = [provider]
        let mode = Mode(name: "Weekly product reviews, engineering updates and customer interviews • 日本語 👩🏽‍💻",
                        kind: .custom(instructions: "Summarize decisions and deadlines. Keep the original names and dates."),
                        polish: .llm(provider.id))
        client.settings.modes.append(mode)
        client.settings.mode = mode.id
        client.vocabulary.insert(VocabEntry(term: "International Association of Accessibility Professionals • 東京支部",
            heardAs: ["international association of accessibility professionals", "I A A P", "アクセシビリティ", "Tokyo chapter",
                      "international accessibility professionals"], hits: 1_234_567), at: 0)
        client.vocabulary.append(VocabEntry(term: "👩🏽‍💻 Đặng Thị Ngọc Hân", heardAs: ["Dang Ti", "نور الهدى"]))
        let notes = "Send the note secret report to Aleksandra Wiśniewska-Kowalczyk before Friday. 来週の会議は午後二時からです。 👩🏽‍💻"
        let first = client.entries[0]
        client.entries = (0..<1000).map { i in
            var entry = first
            entry.id = HistoryId()
            entry.createdAt -= UInt64(i * 35_000)
            entry.mode = mode.id
            entry.audioMs = i == 0 ? 3_762_000 : 28_000
            entry.app = i == 2 ? nil : AppContext(appName: "Northwind Workspace • International Product Development & Operations")
            entry.finalText = i == 1 ? String(repeating: notes + " ", count: 18) : notes
            entry.rawText = "Um, " + entry.finalText
            entry.status = i == 1 ? .notPasted(.secureField) : i == 2 ? .cancelled : .delivered
            return entry
        }
    }
}

struct RenderFixtures {
    let catalog: [ModelSpec]
    let defaults: Settings
    let sample: CaptureSample?

    init(in directory: URL) throws {
        let home = directory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: home) }
        let core = try InflectHandle(dataDir: home.path)
        catalog = try core.catalogModels().map(ModelSpec.init)
        defaults = Settings(core.settings())
        try core.shutdown()
        if let path = ProcessInfo.processInfo.environment["INFLECT_CHECK_TAKE"] {
            sample = try JSONDecoder().decode(CaptureSample.self, from: Data(contentsOf: URL(filePath: path)))
        } else { sample = nil }
    }

    func store(_ scenario: Scenario) throws -> Store {
        try scenario.store(defaults: defaults, catalog: catalog, sample: sample)
    }
}

extension SnapshotRenderer {
    static func scenarios(to directory: URL) throws {
        let fixtures = try RenderFixtures(in: directory)

        for scenario in Scenario.allCases {
            let folder = directory.appending(path: scenario.rawValue, directoryHint: .isDirectory)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let store = try fixtures.store(scenario)
            func render(_ name: String, @ViewBuilder _ view: () -> some View) throws {
                try writePair(to: folder, name: name) {
                    ZStack {
                        Onset.desktop
                        view().windowSurface()
                    }.onset(store).environment(\.appearsActive, true)
                }
            }
            func menu(_ name: String) throws {
                try render(name) { MenuPopover(open: { _ in }, setup: {}, demo: {}, correct: {}) }
            }
            func workspace(_ name: String, _ section: SectionName, correcting: Bool = false, mode: Mode? = nil,
                           preset: ProviderPreset = .openai, verdict: ConnectionVerdict? = nil) throws {
                store.section = section
                try render(name) {
                    Workspace(correcting: correcting, editing: mode, preset: preset, connection: verdict)
                        .frame(width: LayoutSize.window.width, height: LayoutSize.window.height)
                }
            }

            try menu("menu")
            try render("status") {
                HStack(spacing: Space.gap) {
                    ForEach(Glyph.allCases, id: \.self) { glyph in
                        Image(nsImage: glyph.image).frame(width: LayoutSize.target, height: Space.section)
                    }
                }.padding(Space.gap)
            }
            if scenario == .engine {
                try writePair(to: folder, name: "error") {
                    ZStack { Onset.desktop; PillExample(state: .error(Scenario.engineError), sample: nil).fixedSize() }
                }
                try writePair(to: folder, name: "saved", size: CGSize(width: 560, height: 192)) {
                    ZStack {
                        Onset.desktop
                        VStack(spacing: Space.gap) {
                            PillExample(state: .saved(.deliveryFailed), sample: nil).fixedSize()
                            PillExample(state: .saved(.secureField), sample: nil).fixedSize()
                        }
                    }
                }
            }
            try workspace("history", .history)
            try workspace("modes", .modes)
            try workspace("vocabulary", .vocabulary)
            for kind in ModelKind.allCases {
                store.modelKind = kind
                try workspace(kind.rawValue.lowercased(), .models)
            }
            try workspace("providers", .providers, verdict: scenario == .rejected ?
                          .badKey(detail: "The provider rejected this API key. Replace it, save, and test again.") : nil)
            for tab in SettingsTab.allCases {
                store.tab = tab
                try workspace(String(describing: tab), .settings)
            }
            for step in [SetupStep.welcome, .access, .model, .test] {
                try render("setup-\(step)") {
                    Setup(step: step, downloading: scenario.downloadingModel, finish: {})
                }
            }
            try writePair(to: folder, name: "pills", size: CGSize(width: 1200, height: 800)) {
                ZStack {
                    Onset.desktop
                    StripExamples(store: store, sample: fixtures.sample)
                }.onset(store)
            }

            if scenario == .rulesOnly || scenario == .typical, let client = store.engine as? MockEngineClient {
                client.entries[0].mode = "prompt"
                client.entries[0].rewrite = scenario == .typical ? "Rewritten on this Mac" : "Word rules only: no language model"
                store.reload()
                store.section = .history
                try render("history-rewrite") {
                    MainWindow { HistoryPage(raw: true) }.frame(width: LayoutSize.window.width, height: LayoutSize.window.height)
                }
            }
            if scenario == .rulesOnly, let model = store.missingLanguageModel {
                store.section = .history
                try render("compact-history") {
                    Workspace().frame(width: LayoutSize.compactWindow.width, height: LayoutSize.compactWindow.height)
                }
                try workspace("local", .providers, preset: .builtin)
                try workspace("new-mode", .modes, mode: Mode(name: "", kind: .custom(instructions: ""), polish: .llm("local")))
                for (name, phase) in [("downloading", DownloadPhase.downloading),
                                      ("failed", .failed(message: "Check your internet connection, then try again."))] {
                    store.engine.observer?(.downloadProgress(DownloadProgress(modelId: model.id,
                        downloadedBytes: model.sizeBytes * 38 / 100, totalBytes: model.sizeBytes, phase: phase)))
                    try menu("menu-" + name)
                    try workspace("history-" + name, .history)
                    try workspace("local-" + name, .providers, preset: .builtin)
                }
            }

            guard [.fresh, .typical, .worst].contains(scenario) else { continue }
            try workspace("local", .providers, preset: .builtin)
            try workspace("endpoint", .providers, preset: .custom)
            try workspace("new-mode", .modes, mode: Mode(name: "", kind: .custom(instructions: "")))
            if let mode = store.settings.modes.last(where: \.custom) {
                try workspace("edit-mode", .modes, mode: mode)
                try render("preview") { ModePreview(mode: mode) }
            }
            try render("add-word") { WordEditor(word: VocabEntry(term: "", heardAs: [""]), remove: {}) }
            if let word = store.vocabulary.first, let entry = store.history.first {
                try workspace("fix-word", .history, correcting: true)
                try render("edit-word") { WordEditor(word: word, remove: {}) }
                try render("delete-word") { DeleteWord(word: word) }
                try render("correction") {
                    CorrectionView(state: .correction(entry.id, heard: word.heardAs[0], replacement: word.term)).fixedSize()
                }
                try render("remembered") { CorrectionView(state: .remembered(word.term)).fixedSize() }
            }
            try render("storage") { StorageManager() }
            try render("add-model") {
                AddModel(kind: .speech, link: "https://huggingface.co/ggml-org/whisper-large-v3-turbo",
                         model: scenario == .fresh ? nil : store.catalog.last(where: { $0.kind == .speech }))
            }
            try render("shortcut") { ShortcutRecorder() }
            try render("license") { LicenseView(close: {}) }

            if scenario == .typical {
                for section in SectionName.allCases {
                    store.section = section
                    try render("compact-" + section.rawValue.lowercased()) {
                        Workspace().frame(width: LayoutSize.compactWindow.width, height: LayoutSize.compactWindow.height)
                    }
                }
                for tab in [SettingsTab.general, .privacy] {
                    store.tab = tab
                    try render("compact-\(tab)") {
                        Workspace().frame(width: LayoutSize.compactWindow.width, height: LayoutSize.compactWindow.height)
                    }
                }
                store.section = .history
                try render("history-search") {
                    MainWindow { HistoryPage(query: "Helsinki") }.frame(width: LayoutSize.window.width, height: LayoutSize.window.height)
                }
                store.section = .vocabulary
                try render("word-search") {
                    MainWindow { VocabularyPage(query: "Helsinki") }.frame(width: LayoutSize.window.width, height: LayoutSize.window.height)
                }
                try render("setup-complete") { Setup(step: .model, downloading: true, finish: {}) }
                if let entry = store.history.first {
                    store.engine.observer?(.dictationFinished(entry))
                    try render("setup-success") { Setup(step: .test, text: entry.finalText, finish: {}) }
                }
                store.engine.observer?(.statusChanged(.recording(.hold)))
                if let level = fixtures.sample?.levels.max() {
                    store.engine.observer?(.audioLevel(.init(rms: level, peak: level)))
                }
                try menu("listening")
                store.engine.observer?(.statusChanged(.ready))
                if let client = store.engine as? MockEngineClient {
                    store.section = .history
                    client.entries[0].status = .cancelled
                    client.entries[1].status = .notPasted(.deliveryFailed)
                    client.entries[2].status = .notPasted(.secureField)
                    client.entries[2].app = nil
                    client.entries[2].sensitive = true
                    store.reload()
                    try menu("menu-recovery")
                    try workspace("history-recovery", .history)
                    try render("history-revealed") {
                        MainWindow { HistoryPage(disclosure: .open(client.entries[2].id), copied: client.entries[0].id) }
                            .frame(width: LayoutSize.window.width, height: LayoutSize.window.height)
                    }
                    client.entries[0].sensitive = true
                    client.entries[1].status = .delivered
                    client.entries[1].sensitive = true
                    store.reload()
                    try menu("menu-sensitive")
                    try workspace("history-hidden", .history)
                }
                if let client = store.engine as? MockEngineClient {
                    // A dictation an app rule wrote: its style in the meta line, the rule in the tooltip.
                    client.entries[1].status = .delivered
                    client.entries[1].sensitive = false
                    client.entries[1].app = AppContext(bundleId: "com.apple.Terminal", appName: "Terminal")
                    client.entries[1].mode = Style.prompt.modeId
                    client.entries[1].style = AppliedStyle(style: .prompt, ruleId: "terminals", appChanged: false)
                    client.entries[1].rawText = "Um, can you check why the refresh token expires after 5 minutes instead of 30?"
                    client.entries[1].finalText = "Check why the refresh token expires after 5 minutes instead of 30."
                    store.reload()
                    try workspace("history-style", .history)
                }
                store.perform { try $0.clearHistory() }
                try menu("first")
                store.togglePause()
                try menu("paused")
                store.togglePause()
                store.update { $0.history.enabled = false; $0.paste.pasteAtCursor = false }
                try menu("history-off")
                try workspace("history-off-page", .history)
                store.update { $0.history.enabled = true }
                try menu("clipboard")
                store.tab = .general
                try workspace("clipboard-settings", .settings)
                store.update { $0.appStyles.enabled = true }
                try render("app-styles") {
                    MainWindow { SettingsPage(compact: false) }.frame(width: LayoutSize.window.width, height: 1500)
                }
                store.update { $0.appStyles.enabled = false }
            }
        }
    }
}
