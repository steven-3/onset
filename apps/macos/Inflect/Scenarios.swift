import InflectCore
import SwiftUI

enum Scenario: String, CaseIterable {
    case fresh, typical, worst
    case noModel = "no-model", downloading, failed
    /// A speech model, and no language model for Professional.
    case rulesOnly = "no-language-model"
    case microphone, accessibility, monitoring = "input-monitoring", rejected, engine

    static let engineError = "Could not open the audio input. The selected microphone was disconnected while recording. Choose another input in Settings."
    var downloadingModel: Bool { self == .downloading || self == .failed }

    func store(defaults: Settings, catalog: [ModelSpec], sample: CaptureSample?) throws -> Store {
        let client = MockEngineClient(isDemo: false)
        client.settings = defaults
        client.front = AppContext(bundleId: "com.apple.Terminal", appName: "Terminal")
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
            for kind in ModelKind.choices where !(self == .rulesOnly && kind == .llm) {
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
        store.autoHere = client.autoChoiceHere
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
        client.settings.pick(mode.pick)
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
    /// Tall enough to show a long page to its end.
    private static let wholePage: CGFloat = 1360

    static func scenarios(to directory: URL) throws {
        let fixtures = try RenderFixtures(in: directory)
        try helperScenes(to: directory.appending(path: "t3-code", directoryHint: .isDirectory), fixtures.store(.typical))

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
                try render(name) { MenuPopover(open: { _ in }, setup: {}, demo: {}) }
            }
            func window(_ name: String, size: CGSize = LayoutSize.window, @ViewBuilder _ view: () -> some View) throws {
                try writePair(to: folder, name: name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                    ZStack { Onset.desktop; view().windowProof(size) }.onset(store).environment(\.appearsActive, true)
                }
            }
            func workspace(_ name: String, _ section: SectionName, correcting: Bool = false, height: CGFloat = LayoutSize.window.height) throws {
                store.section = section
                try window(name, size: CGSize(width: LayoutSize.window.width, height: height)) { Workspace(correcting: correcting) }
            }
            func service(_ name: String, _ preset: ProviderPreset, verdict: ConnectionVerdict? = nil) throws {
                let saved = store.settings.providers.first { $0.id == preset.id }
                try render(name) { ServiceSheet(preset: preset, saved: saved, example: verdict) }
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
                    ZStack { Onset.desktop; BarPicture(.error(Scenario.engineError)).floating }
                }
                try writePair(to: folder, name: "saved", size: CGSize(width: 560, height: 192)) {
                    ZStack {
                        Onset.desktop
                        VStack(spacing: Space.gap) {
                            BarPicture(.notPasted(.deliveryFailed)).floating
                            BarPicture(.notPasted(.secureField)).floating
                            BarPicture(.notPasted(.secureField, blockedBy: "1Password")).floating
                        }
                    }
                }
            }
            try workspace("history", .history)
            try workspace("modes", .modes, height: Self.wholePage)
            try workspace("vocabulary", .vocabulary)
            try workspace("models", .models, height: Self.wholePage)
            try service("service", .openai, verdict: scenario == .rejected ?
                        .badKey(detail: "The provider rejected this API key. Replace it, save, and test again.") : nil)
            if scenario == .typical, let client = store.engine as? MockEngineClient {
                let plan = ProviderConfig(id: .chatgpt, name: "ChatGPT", kind: .chatGpt(model: "gpt-6-luna", key: "sample"))
                func chatgpt(_ name: String, _ state: FfiChatGptState, limit: Bool = false, fixing: Bool = false, problem: String? = nil) throws {
                    let known = state != .signedOut && state != .waitingForBrowser
                    client.chatgpt = ChatGptStatus(state: state, email: known ? "person@example.com" : nil, knowsAccount: known,
                                                   limitReached: limit, problem: problem)
                    client.deleteProvider(plan.id)
                    if known { client.createProvider(plan) }
                    client.settings.fixSlips = fixing ? plan.id : nil
                    store.reload()
                    store.chatgpt = client.chatgpt
                    try render("chatgpt-" + name) { ChatGptSheet() }
                }
                try chatgpt("signed-out", .signedOut)
                try chatgpt("declined", .signedOut, problem: "The sign-in was declined in the browser.")
                try chatgpt("waiting", .waitingForBrowser)
                try chatgpt("plan-off", .connected(planUse: false))
                try chatgpt("again", .signInAgain)
                try chatgpt("limit", .connected(planUse: true), limit: true, fixing: true)
                try chatgpt("signed-in", .connected(planUse: true))
                try chatgpt("in-use", .connected(planUse: true), fixing: true)
                try render("chatgpt-settings") { ChatGptSheet(managing: true) }
                try workspace("models-chatgpt", .models, height: LayoutSize.window.height + LayoutSize.header * 2)
                client.deleteProvider(plan.id)
                store.reload()
            }
            for tab in SettingsTab.allCases {
                store.tab = tab
                try workspace(String(describing: tab), .settings, height: tab == .general ? Self.wholePage : LayoutSize.window.height)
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
                client.entries[0].rewrite = scenario == .typical ? "Rewritten on this Mac" : "Word rules only: no language model for this mode"
                store.reload()
                store.section = .history
                try window("history-rewrite") { MainWindow { HistoryPage(raw: true) } }
            }
            if scenario == .typical {
                store.pick(.mode(id: "casual"))
                store.section = .modes
                try menu("menu-casual")
                try workspace("modes-casual", .modes)
                try window("modes-casual-apps", size: CGSize(width: LayoutSize.window.width, height: Self.wholePage)) {
                    MainWindow { ModesPage(showsApps: true) }
                }
                store.pick(.auto)
            }
            if scenario == .rulesOnly, let model = store.missingLanguageModel {
                store.section = .history
                try window("compact-history", size: LayoutSize.compactWindow) { Workspace() }
                try render("new-mode") { ModeEditor(mode: Mode(name: "", kind: .custom(instructions: ""), polish: .llm("local"))) }
                if let client = store.engine as? MockEngineClient, let editor = store.catalog.first(where: { $0.license.hasPrefix("AGPL") }) {
                    let own = Mode(name: "Meeting notes", kind: .custom(instructions: "Write short bullet points."), polish: .llm("local"))
                    store.perform { try $0.createMode(own) }
                    client.install(editor)
                    store.reload()
                    try workspace("models-dictation-only", .models, height: Self.wholePage)
                    try workspace("modes-dictation-only", .modes)
                    try render("storage") { StorageManager() }
                    store.perform { try $0.deleteModel(editor.id) }
                    store.perform { try $0.deleteMode(own.id) }
                }
                for (name, phase) in [("downloading", DownloadPhase.downloading),
                                      ("failed", .failed(message: "Check your internet connection, then try again."))] {
                    store.engine.observer?(.downloadProgress(DownloadProgress(modelId: model.id,
                        downloadedBytes: model.sizeBytes * 38 / 100, totalBytes: model.sizeBytes, phase: phase)))
                    try menu("menu-" + name)
                    try workspace("history-" + name, .history)
                    try workspace("models-" + name, .models, height: Self.wholePage)
                }
            }

            guard [.fresh, .typical, .worst].contains(scenario) else { continue }
            try service("endpoint", .custom)
            try render("new-mode") { ModeEditor(mode: Mode(name: "", kind: .custom(instructions: ""), polish: .llm("local"))) }
            if let mode = store.settings.modes.first(where: { $0.kind == .professional }) {
                try render("edit-built-in-mode") { ModeEditor(mode: mode) }
            }
            if let mode = store.settings.modes.last(where: \.custom) {
                try render("edit-mode") { ModeEditor(mode: mode) }
                try render("preview") { ModePreview(mode: mode) }
            }
            try render("add-word") { WordEditor(word: VocabEntry(term: "", heardAs: [""]), remove: {}) }
            if let word = store.vocabulary.first, !store.history.isEmpty {
                try workspace("fix-word", .history, correcting: true)
                try render("edit-word") { WordEditor(word: word, remove: {}) }
                try render("delete-word") { DeleteWord(word: word) }
                try render("remembered") { RememberedView(term: word.term).fixedSize() }
            }
            try render("storage") { StorageManager() }
            try render("add-model") {
                AddModel(link: "https://huggingface.co/ggml-org/whisper-large-v3-turbo",
                         model: scenario == .fresh ? nil : store.catalog.last(where: { $0.kind == .speech }))
            }
            try render("shortcut") { ShortcutRecorder() }
            try render("shortcut-paste-last") { ShortcutRecorder(use: .pasteLast) }
            try render("license") { LicenseView(close: {}) }

            if scenario == .typical {
                for section in SectionName.allCases {
                    store.section = section
                    try window("compact-" + section.rawValue.lowercased(), size: LayoutSize.compactWindow) { Workspace() }
                }
                for tab in [SettingsTab.general, .privacy] {
                    store.tab = tab
                    try window("compact-\(tab)", size: LayoutSize.compactWindow) { Workspace() }
                }
                store.section = .history
                try window("history-search") { MainWindow { HistoryPage(query: "Helsinki") } }
                store.section = .vocabulary
                try window("word-search") { MainWindow { VocabularyPage(query: "Helsinki") } }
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
                let update = StagedUpdate(channel: .stable, version: "0.2.0", build: 202612221200, commit: "", notesUrl: "",
                                          assetPath: "", size: 0, sha256: "")
                store.tab = .general
                for (name, state) in [("update", UpdateState.ready(update)), ("updating", .downloading(version: "0.2.0")),
                                      ("update-failed", .failed(.replaceByHand, releasesUrl: ""))] {
                    store.engine.observer?(.updateStateChanged(state))
                    try menu("menu-" + name)
                    try workspace("general-" + name, .settings, height: Self.wholePage)
                }
                store.engine.observer?(.updateStateChanged(.idle))
                store.update { $0.pasteLast.enabled = true }
                try workspace("general-paste-last", .settings, height: Self.wholePage)
                store.update { $0.pasteLast.enabled = false }
                if let client = store.engine as? MockEngineClient,
                   let model = store.catalog.first(where: { $0.kind == .speaker }),
                   let other = store.catalog.first(where: { $0.kind == .speech && !$0.capabilities.wordTimings }) {
                    store.update { $0.ownVoice = true }
                    for (name, phase) in [("downloading", DownloadPhase.downloading),
                                          ("failed", .failed(message: "Check your internet connection, then try again."))] {
                        store.engine.observer?(.downloadProgress(DownloadProgress(modelId: model.id,
                            downloadedBytes: model.sizeBytes * 38 / 100, totalBytes: model.sizeBytes, phase: phase)))
                        try workspace("general-own-voice-" + name, .settings, height: Self.wholePage)
                    }
                    store.engine.observer?(.downloadProgress(DownloadProgress(modelId: model.id,
                        downloadedBytes: model.sizeBytes, totalBytes: model.sizeBytes, phase: .completed)))
                    store.perform { try $0.deleteModel(model.id) }
                    let speech = store.settings.speechModel
                    client.install(other)
                    store.update { $0.speechModel = other.id }
                    try workspace("general-own-voice-unavailable", .settings, height: Self.wholePage)
                    store.update { $0.speechModel = speech }
                    store.perform { try $0.deleteModel(other.id) }
                }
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
                    try window("history-revealed") {
                        MainWindow { HistoryPage(disclosure: .open(client.entries[2].id), copied: client.entries[0].id) }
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
            }
        }
    }
}

/// News of T3 Code for pictures and checks, sent through the engine the way the helper sends it.
final class HelperSample {
    static let server = "https://studio-mac.example.ts.net"
    static let laptop = "https://laptop.example.ts.net"
    static let threads = [
        ("Fix the login page", "Should the reset link stay valid for one hour, or for a whole day as it does now? The help page says a day."),
        ("Move the invoices to the new API", "npm install stripe"),
        ("Rename the exported settings", "Which of the two names should the file keep?"),
        ("Write the release notes for version 4, with everything customers asked for since the summer", "Are these highlights right?"),
        ("Check why the nightly build is slow", "May I delete the old build folder?"),
    ]
    private let desk: FfiHelperDesk
    var choice = FfiHelperSettings(waiting: true, finished: true, failed: true, servers: [])
    var now: UInt64 = 1_798_360_920_000

    /// Nothing is connected without `name`.
    init(_ name: String? = "Studio Mac") {
        desk = FfiHelperDesk(servers: [])
        if let name { send(["event": "connected", "server": Self.server, "name": name]) }
    }

    @discardableResult func send(_ event: [String: Any]) -> FfiHelperOrders {
        let body = (try? JSONSerialization.data(withJSONObject: event)) ?? Data()
        let length = withUnsafeBytes(of: UInt32(body.count).littleEndian) { Data($0) }
        return desk.receive(bytes: length + body, now: now)
    }

    private func item(_ state: String, _ thread: Int) -> [String: Any] {
        let (title, line) = Self.threads[thread]
        return ["id": "t3_code:mini:\(thread)", "source": "t3_code", "server": Self.server, "state": state, "place": "Website",
                "title": title, "line": line, "time": now - UInt64(thread) * 420_000, "link": NSNull()]
    }

    func news(_ state: String, _ thread: Int = 0) { send(["event": state, "item": item(state, thread)]) }
    func answered(_ thread: Int) { send(["event": "no_longer_waiting", "ids": ["t3_code:mini:\(thread)"]]) }
    func connect() { _ = desk.connect(address: Self.server) }
    func later() { desk.later(now: now) }

    func view(free: Bool = true) -> FfiHelperView { desk.view(choice: choice, free: free, menuOpen: false, now: now) }
}

extension SnapshotRenderer {
    /// Everything the app shows about the threads of T3 Code.
    private static func helperScenes(to folder: URL, _ store: Store) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let client = store.engine as? MockEngineClient else { return }
        func shows(_ sample: HelperSample, _ support: HelperState.Support = .ready) {
            client.helper = HelperState(support: support, view: sample.view())
        }
        func picture(_ name: String, @ViewBuilder _ view: () -> some View) throws {
            try writePair(to: folder, name: name) {
                ZStack { Onset.desktop; view().windowSurface() }.onset(store).environment(\.appearsActive, true)
            }
        }

        // The alerts, below the menu bar and around a notch.
        var alerts: [HelperAlert] = []
        for told in [[("waiting", 0)], [("waiting", 1)], [("waiting", 3)], [("finished", 0)], [("failed", 3)],
                     [("waiting", 0), ("waiting", 1), ("finished", 2)], [("finished", 0), ("failed", 1)]] {
            let sample = HelperSample()
            for (state, thread) in told { sample.news(state, thread) }
            alerts += [sample.view().alert].compactMap(\.self)
        }
        for (name, notch) in [("alerts", nil), ("alerts-notch", CGSize(width: 200, height: 38))] as [(String, CGSize?)] {
            try writePair(to: folder, name: name, size: CGSize(width: 1160, height: 640)) {
                ZStack {
                    Onset.desktop
                    HStack(alignment: .top, spacing: Space.section) {
                        ForEach(0..<2, id: \.self) { column in
                            VStack(spacing: Space.section) {
                                ForEach(alerts.indices.filter { $0 % 2 == column }, id: \.self) { index in
                                    let bar = BarPicture(.alert(alerts[index]))
                                    if let notch { bar.around(notch).fixedSize() } else { bar.floating }
                                }
                            }
                        }
                    }
                }.onset(store)
            }
        }

        // The menu, and its icon in the menu bar.
        for count in [1, 3, 5] {
            let sample = HelperSample()
            for thread in 0..<count { sample.news("waiting", thread) }
            shows(sample)
            try picture("menu-\(count)") { MenuPopover(open: { _ in }, setup: {}, demo: {}) }
        }
        try writePair(to: folder, name: "icon", size: CGSize(width: 480, height: 96)) {
            ZStack {
                Onset.canvas
                HStack(spacing: Space.gap) {
                    ForEach(Glyph.allCases, id: \.self) { glyph in
                        ForEach([false, true], id: \.self) { Image(nsImage: glyph.image(waiting: $0)) }
                    }
                }
            }
        }

        // Settings, without a machine and with one or two in every standing.
        store.section = .settings
        store.tab = .general
        func settings(_ name: String) throws {
            let size = CGSize(width: LayoutSize.window.width, height: 1960)
            try writePair(to: folder, name: "settings-" + name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                ZStack { Onset.desktop; Workspace().windowProof(size) }.onset(store).environment(\.appearsActive, true)
            }
        }
        let nothing = HelperSample(nil)
        for (name, support) in [("none", .ready), ("old-system", .oldSystem), ("not-built", .notBuilt)] as [(String, HelperState.Support)] {
            shows(nothing, support)
            try settings(name)
        }
        for event in ["connected", "sign_in_needed", "unreachable", "too_old"] {
            let sample = HelperSample()
            if event != "connected" {
                sample.send(["event": "connected", "server": HelperSample.laptop, "name": "Laptop"])
                sample.send(["event": event, "server": HelperSample.laptop])
            }
            shows(sample)
            try settings(event.replacingOccurrences(of: "_", with: "-"))
        }

        // The sheet from the address to the name.
        for (name, events) in [
            ("address", []),
            ("asking", [["asks": true]]),
            ("browser", [["asks": true], ["event": "sign_in", "server": HelperSample.server, "url": HelperSample.server + "/oauth"]]),
            ("refused", [["asks": true], ["event": "refused", "server": HelperSample.server, "why": "not_found"]]),
            ("bad-address", [["asks": true], ["event": "refused", "server": "", "why": "bad_address"]]),
            ("done", [["asks": true], ["event": "sign_in", "server": HelperSample.server, "url": HelperSample.server + "/oauth"],
                      ["event": "connected", "server": HelperSample.server, "name": "Studio Mac"]]),
        ] as [(String, [[String: Any]])] {
            let sample = HelperSample(nil)
            for event in events { if event["asks"] != nil { sample.connect() } else { sample.send(event) } }
            shows(sample)
            try picture("connect-" + name) { HelperSheet(address: events.isEmpty ? "" : HelperSample.server + "/mcp") }
        }
        shows(nothing)
    }
}
