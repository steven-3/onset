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
        if let index = CommandLine.arguments.firstIndex(of: "--wallpaper") {
            guard let path = CommandLine.arguments.dropFirst(index + 1).first,
                  let image = NSImage(contentsOfFile: path) else { throw CocoaError(.fileReadUnknown) }
            wallpaper = image
        }
        defer { endPictures() }
        if let index = CommandLine.arguments.firstIndex(of: "--only") {
            guard let list = CommandLine.arguments.dropFirst(index + 1).first, !list.isEmpty else { throw CocoaError(.fileReadUnknown) }
            pages = Set(list.split(separator: ",").map(String.init))
        }
        let fixtures = try RenderFixtures(in: directory)
        try helperScenes(to: directory.appending(path: "t3-code", directoryHint: .isDirectory), fixtures.store(.typical))
        try threadScenes(to: directory.appending(path: "threads", directoryHint: .isDirectory), fixtures.store(.typical))
        try talkScenes(to: directory.appending(path: "talk", directoryHint: .isDirectory), fixtures.store(.typical))
        try toolScenes(to: directory.appending(path: "tools", directoryHint: .isDirectory), fixtures.store(.typical))
        try guestScenes(to: directory.appending(path: "guests", directoryHint: .isDirectory), fixtures.store(.typical))
        try agendaScenes(to: directory.appending(path: "agenda", directoryHint: .isDirectory), fixtures.store(.typical))

        if CommandLine.arguments.contains("--helpers-only") { return }
        for scenario in Scenario.allCases {
            if !pages.isEmpty && !pages.contains(where: { $0.hasPrefix(scenario.rawValue + "/") }) { continue }
            let folder = directory.appending(path: scenario.rawValue, directoryHint: .isDirectory)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let store = try fixtures.store(scenario)
            func render(_ name: String, @ViewBuilder _ view: () -> some View) throws {
                try writePair(to: folder, name: name) {
                    ZStack {
                        if wallpaper == nil { Onset.desktop }
                        view().windowSurface()
                    }.onset(store).environment(\.appearsActive, true)
                }
            }
            func menu(_ name: String) throws {
                try render(name) { MenuPopover(open: { _ in }, setup: {}, demo: {}) }
            }
            func window(_ name: String, size: CGSize = LayoutSize.window, @ViewBuilder _ view: () -> some View) throws {
                try writePair(to: folder, name: name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                    ZStack { if wallpaper == nil { Onset.desktop }; view().windowProof(size) }.onset(store).environment(\.appearsActive, true)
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
                try chatgpt("asked", .waitingForBrowser)
                try render("chatgpt-waiting") { ChatGptSheet(signInPage: URL(string: "https://example.com")) }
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
            try workspace("buddy", .buddy, height: GlassToken.fullBuddy)
            for tab in SettingsTab.allCases {
                store.tab = tab
                try workspace(String(describing: tab), .settings, height: tab == .general ? GlassToken.fullSettings : LayoutSize.window.height)
            }
            for step in [SetupStep.welcome, .access, .model, .test, .buddy] {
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
            try render("shortcut-talk") { ShortcutRecorder(use: .talk) }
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
                    try workspace("general-" + name, .settings, height: GlassToken.fullSettings)
                }
                store.engine.observer?(.updateStateChanged(.idle))
                store.update { $0.pasteLast.enabled = true }
                try workspace("general-paste-last", .settings, height: GlassToken.fullSettings)
                store.update { $0.pasteLast.enabled = false }
                if let client = store.engine as? MockEngineClient,
                   let model = store.catalog.first(where: { $0.kind == .speaker }),
                   let other = store.catalog.first(where: { $0.kind == .speech && !$0.capabilities.wordTimings }) {
                    store.update { $0.ownVoice = true }
                    for (name, phase) in [("downloading", DownloadPhase.downloading),
                                          ("failed", .failed(message: "Check your internet connection, then try again."))] {
                        store.engine.observer?(.downloadProgress(DownloadProgress(modelId: model.id,
                            downloadedBytes: model.sizeBytes * 38 / 100, totalBytes: model.sizeBytes, phase: phase)))
                        try workspace("general-own-voice-" + name, .settings, height: GlassToken.fullSettings)
                    }
                    store.engine.observer?(.downloadProgress(DownloadProgress(modelId: model.id,
                        downloadedBytes: model.sizeBytes, totalBytes: model.sizeBytes, phase: .completed)))
                    store.perform { try $0.deleteModel(model.id) }
                    let speech = store.settings.speechModel
                    client.install(other)
                    store.update { $0.speechModel = other.id }
                    try workspace("general-own-voice-unavailable", .settings, height: GlassToken.fullSettings)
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
    let desk: FfiHelperDesk
    var choice: FfiHelperSettings = {
        var choice = HelperChoice()
        (choice.calendar, choice.reminders) = (true, true)
        return choice.record
    }()
    var now: UInt64 = 1_798_360_920_000

    /// The reminders that are not done.
    var open: [FfiOpenReminder] = []
    /// What is selected in the app in front.
    var selected = FfiSelected.nothing
    /// What Spotlight finds.
    var files = FileSample.all

    /// Nothing is connected without `name`.
    init(_ name: String? = "Studio Mac", desk: FfiHelperDesk = FfiHelperDesk(servers: [], told: [])) {
        self.desk = desk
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

    func view(free: Bool = true) -> FfiHelperView {
        desk.view(choice: choice, screen: FfiHelperScreen(free: free, barFree: free, away: false, menuOpen: false, idleMs: 0), now: now)
    }

    /// Gives it what a calendar and a list of reminders would, at `clock` of a day in December.
    func agenda(_ clock: String, _ items: AgendaItems, twelveHours: Bool = false) {
        now = AgendaSample.time(0, clock)
        desk.setAgenda(events: items.events, reminders: items.reminders,
                       zone: FfiAgendaZone(offsets: [FfiAgendaOffset(since: 0, seconds: 0)], twelveHours: twelveHours), now: now)
    }
    func stopKind() { _ = desk.stopKind(now: now) }
    /// Says `words` to Onset. `done` is how the order went.
    func say(_ words: String, _ done: ((UInt64) -> FfiTalkDone)? = nil, service: String? = "OpenRouter") {
        let order = order(words, service: service)
        var asked: UInt64 = 0
        if case .ask(let id, _, _, _, _) = order { asked = id }
        if case .look(let id, _) = order { asked = id }
        if let done { desk.talkDone(done: done(asked), now: now) }
    }

    /// What the app would do for these words, with made-up lists of files and apps.
    func order(_ words: String, service: String? = "OpenRouter") -> FfiTalkOrder {
        var order = desk.talked(words: words, choice: choice, service: service,
                                zone: FfiAgendaZone(offsets: [FfiAgendaOffset(since: 0, seconds: 0)], twelveHours: false), now: now)
        if order == .readSelection { order = desk.takeSelection(found: selected, now: now) }
        if case .findReminders = order { order = desk.pickReminder(reminders: open, now: now) }
        if order == .findApp { order = desk.pickApp(apps: AppSample.all, now: now) }
        if case .findFiles = order { order = desk.pickFile(files: files, now: now) }
        if order == .findRunning { order = desk.pickRunning(apps: RunningSample.all, now: now) }
        return order
    }
}

/// Made-up events and reminders, for pictures, checks and the demo.
final class AgendaSample: AgendaSource {
    var onChange: (() -> Void)?
    var answers: [AgendaKind: AgendaAccess] = [:]
    /// What the user answers when macOS asks.
    var answer = AgendaAccess.granted
    var items = AgendaItems()
    var fails = false
    private(set) var asked: [AgendaKind] = []
    private(set) var reads = 0
    private(set) var finished: [String] = []
    private(set) var rested = false

    #if WALKTHROUGH
    /// Allowed already, with a call in ten and a half minutes and a reminder in one.
    static func trial() -> AgendaSample {
        let sample = AgendaSample()
        sample.answers = [.calendar: .granted, .reminders: .granted]
        var call = event(0, "0:00", "Made-up call", call: true)
        (call.start, call.end) = (Date.now.addingTimeInterval(630).ms, Date.now.addingTimeInterval(4200).ms)
        sample.items = AgendaItems(events: [call], reminders: [
            FfiAgendaReminder(id: "reminder", title: "Made-up reminder", due: Date.now.addingTimeInterval(60).ms, wholeDay: false),
        ])
        return sample
    }
    #endif

    /// A Tuesday in Greenwich.
    static func time(_ day: Int, _ clock: String) -> UInt64 {
        let parts = clock.split(separator: ":").compactMap { Int($0) }
        return UInt64((20_445 + day) * 86_400 + parts[0] * 3600 + parts[1] * 60) * 1000
    }
    static func event(_ day: Int, _ clock: String, _ title: String, place: String = "", call: Bool = false) -> FfiAgendaEvent {
        let start = time(day, clock)
        return FfiAgendaEvent(id: title, title: title, place: place, texts: call ? ["https://meet.google.com/abc-defg-hij"] : [],
                              start: start, end: start + 3_600_000, travelMs: 0, allDay: false, skipped: false)
    }
    static func reminder(_ clock: String?, _ title: String) -> FfiAgendaReminder {
        FfiAgendaReminder(id: title, title: title, due: time(0, clock ?? "0:00"), wholeDay: clock == nil)
    }

    func access(_ kind: AgendaKind) -> AgendaAccess { answers[kind] ?? .unasked }
    func ask(_ kind: AgendaKind) async {
        asked.append(kind)
        answers[kind] = answer
    }
    func read(_ kinds: Set<AgendaKind>, _ span: FfiAgendaSpan) async -> AgendaItems {
        (reads, rested) = (reads + 1, false)
        return AgendaItems(events: kinds.contains(.calendar) ? items.events : [], reminders: kinds.contains(.reminders) ? items.reminders : [])
    }
    func done(_ id: String) async -> Bool {
        finished.append(id)
        items.reminders.removeAll { $0.id == id }
        return true
    }
    /// The rhythm of those that repeat, and what `change` did.
    private(set) var rhythms: [String: FfiRepeat] = [:]
    private var before: [String: (FfiAgendaReminder, Int)] = [:]
    func open() async -> [FfiOpenReminder] {
        items.reminders.map { FfiOpenReminder(id: $0.id, title: $0.title, due: $0.due, wholeDay: $0.wholeDay, repeats: rhythms[$0.id] != nil) }
    }
    func change(_ id: String, to: FfiReminderTo) async -> Bool {
        guard !fails else { return false }
        if case .before = to {
            guard let (was, at) = before.removeValue(forKey: id) else { return false }
            items.reminders.removeAll { $0.id == id }
            items.reminders.insert(was, at: min(at, items.reminders.count))
            return true
        }
        guard let at = items.reminders.firstIndex(where: { $0.id == id }) else { return false }
        before[id] = (items.reminders[at], at)
        if case .due(let due, let wholeDay) = to { (items.reminders[at].due, items.reminders[at].wholeDay) = (due, wholeDay) } else { items.reminders.remove(at: at) }
        return true
    }
    func add(_ title: String, due: UInt64, wholeDay: Bool, repeats: FfiRepeat?) async -> String? {
        guard !fails else { return nil }
        rhythms["made \(title)"] = repeats
        items.reminders.append(FfiAgendaReminder(id: "made \(title)", title: title, due: due, wholeDay: wholeDay))
        return "made \(title)"
    }
    func remove(_ id: String) async -> Bool {
        let before = items.reminders.count
        items.reminders.removeAll { $0.id == id }
        return items.reminders.count < before
    }
    func addEvent(_ title: String, start: UInt64, end: UInt64, wholeDay: Bool) async -> String? {
        guard !fails else { return nil }
        items.events.append(FfiAgendaEvent(id: "made \(title)", title: title, place: "", texts: [], start: start, end: end, travelMs: 0, allDay: wholeDay, skipped: false))
        return "made \(title)"
    }
    func removeEvent(_ id: String) async -> Bool {
        let before = items.events.count
        items.events.removeAll { $0.id == id }
        return items.events.count < before
    }
    func page(_ link: FfiAgendaLink) -> URL? {
        if case .call(let web) = link { URL(string: web) } else { nil }
    }
    func rest() { rested = true }
}

/// Opens nothing.
final class AppSample: AppSource {
    static let all = ["Calendar", "Google Chrome", "Google Drive", "Mail", "Safari", "Spotify"].map { FfiApp(name: $0, file: $0, path: "/made-up/\($0).app") }
    var opens = true
    private(set) var opened: [String] = []
    func installed() async -> [FfiApp] { Self.all }
    func open(_ path: String) async -> Bool {
        opened.append(path)
        return opens
    }
}

/// Has a volume and a song of its own.
final class MacSample: MacSource {
    static let state = FfiMacState(battery: FfiBattery(percent: 62, isPluggedIn: false, isCharging: false, minutes: 198),
                                   storage: FfiStorage(free: 96_400_000_000, all: 494_000_000_000), volume: FfiVolume(percent: 40, isMuted: false))
    var state = MacSample.state
    var played = FfiPlayed.silent
    private(set) var plays: [FfiPlay] = []
    func state(_ part: FfiMacPart) async -> FfiMacState { state }
    func turn(_ turn: FfiTurn) async -> (before: FfiVolume?, now: FfiVolume?) {
        let before = state.volume
        state.volume = before.map { ThisMac.wanted(turn, from: $0) }
        return (before, state.volume)
    }
    func play(_ play: FfiPlay) async -> FfiPlayed {
        plays.append(play)
        return played
    }
    /// As with Spotify: without a link there is nothing to play yet.
    private(set) var songs: [FfiSong] = []
    func play(_ song: FfiSong) async -> FfiPlayed? {
        songs.append(song)
        if song.track.isEmpty { return song.isLookedUp ? .searched(app: "Spotify") : nil }
        return .done(play: .play, title: song.title, by: "Ada Example")
    }
    private(set) var spots: [FfiWindowPlace] = []
    func arrange(_ to: FfiWindowPlace, of app: String, waits: Bool) async -> FfiArranged {
        spots.append(to)
        let name = app.hasPrefix("/") ? URL(filePath: app).deletingPathExtension().lastPathComponent : "Made-up"
        return .done(to: to, app: name, wide: 1280, high: 720)
    }
}

/// Finds made-up files, and opens nothing.
final class FileSample: FileSource {
    /// Under the made-up home folder of somebody, `days` before the first one of `AgendaSample`.
    static func file(_ path: String, _ types: [String], days: Int, uses: UInt64 = 1) -> FfiFile {
        let at = AgendaSample.time(-days, "17:20")
        return FfiFile(path: "/Users/ada/" + path, types: types + ["public.data", "public.item"], added: at, changed: at, used: at, uses: uses, isDownload: path.hasPrefix("Downloads/"))
    }
    static let all = [
        file("Documents/Work/Budget 2027.xlsx", ["org.openxmlformats.spreadsheetml.sheet"], days: 0, uses: 12),
        file("Desktop/Budget Lisbon trip.numbers", ["com.apple.iwork.numbers.sffnumbers"], days: 1),
        file("Downloads/Budget proposal from the agency, second version with comments.pdf", ["com.adobe.pdf"], days: 4),
        file("Documents/Archive/Budget 2025.xlsx", ["org.openxmlformats.spreadsheetml.sheet"], days: 60),
        file("Documents/Archive/Budget 2024.xlsx", ["org.openxmlformats.spreadsheetml.sheet"], days: 400),
        file("Documents/Archive/Budget 2023.xlsx", ["org.openxmlformats.spreadsheetml.sheet"], days: 800),
        file("Documents/Resume.pdf", ["com.adobe.pdf"], days: 3),
        file("Downloads/Installer.dmg", ["com.apple.disk-image-udif"], days: 2),
    ]
    var all = FileSample.all
    var went: FfiFileWent?
    private(set) var searches: [FfiFileSearch] = []
    private(set) var opened: [String] = []
    private(set) var shown: [String] = []
    private(set) var folders: [FfiFolder] = []
    func find(_ search: FfiFileSearch) async -> [FfiFile] {
        searches.append(search)
        return all
    }
    func open(_ path: String, shows: Bool) async -> FfiFileWent {
        if shows { shown.append(path) } else { opened.append(path) }
        return went ?? (shows ? .shown : .opened)
    }
    func open(_ folder: FfiFolder) async -> FfiFileWent {
        folders.append(folder)
        return went ?? .opened
    }
}

/// Hides and quits nothing.
final class RunningSample: RunningSource {
    static let all = ["Safari", "Mail", "Spotify", "Finder"].enumerated().map { FfiRunning(name: $1, file: $1, path: "/made-up/\($1).app", isInFront: $0 == 0) }
    var went = FfiAppWent.done
    private(set) var handled: [(FfiAppDo, [String])] = []
    private(set) var panes: [String] = []
    private(set) var sleeps = 0
    func all() -> [FfiRunning] { Self.all }
    func handle(_ does: FfiAppDo, _ paths: [String]) async -> FfiAppWent {
        handled.append((does, paths))
        return went
    }
    func openPane(_ page: String) async -> Bool {
        panes.append(page)
        return true
    }
    func sleepDisplay() async -> Bool {
        sleeps += 1
        return true
    }
}

/// Takes no picture of anything.
final class ScreenshotSample: ScreenshotTaker {
    var answer = FfiTalkDone.shotSaved(path: "/made-up/Screenshot.png")
    private(set) var taken: [(FfiShotOf, copies: Bool)] = []
    func take(_ of: FfiShotOf, copies: Bool) async -> FfiTalkDone {
        taken.append((of, copies))
        return copies ? .shotCopied : answer
    }
}

extension SnapshotRenderer {
    /// Everything the app shows to somebody who talks to it.
    private static func talkScenes(to folder: URL, _ store: Store) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let client = store.engine as? MockEngineClient else { return }
        typealias Sample = AgendaSample
        let long = "Quarterly planning with everybody from design, sales and support, and the new office"
        let day = AgendaItems(events: [Sample.event(0, "10:30", "Design review", call: true), Sample.event(0, "15:30", long), Sample.event(1, "7:10", "Flight to Lisbon")],
                              reminders: [Sample.reminder("9:00", "Water the plants"), Sample.reminder("14:00", "Call the bank"), Sample.reminder(nil, "Pay rent")])
        let question = "How far is the moon?"
        let answer = "About 384,400 km on average. Light takes just over a second to travel from the moon to Earth."
        if pages.isEmpty { try conversation(to: folder, question: question, answer: answer) }
        let said: [(String, ((UInt64) -> FfiTalkDone)?, String?)] = [
            ("What’s next?", nil, nil),
            ("Did I forget something?", nil, nil),
            ("What’s still open?", nil, nil),
            ("What’s on tomorrow?", nil, nil),
            ("Remind me at 5 to call the bank", { _ in .reminded(id: "made") }, nil),
            ("Remind me to buy milk, eggs and bread", { _ in .reminded(id: "made") }, nil),
            ("Put lunch with Ada on my calendar tomorrow at 1", { _ in .eventAdded(id: "made") }, nil),
            ("Put lunch with Ada on my calendar", nil, nil),
            ("Undo that", nil, nil),
            ("Open Google", nil, nil),
            ("Open Photoshop", nil, nil),
            ("Set a pasta timer for 9 minutes", nil, nil),
            ("Take a screenshot", { _ in .shotSaved(path: "/made-up.png") }, nil),
            ("Copy a screenshot of this window", { _ in .shotCopied }, nil),
            ("Take a screenshot", { _ in .shotRefused }, nil),
            (question, nil, "OpenRouter"),
            (question, { .answered(id: $0, answer: answer) }, "OpenRouter"),
            ("What is seventeen times twenty-three, and is that a prime number or not?", { .answered(id: $0, answer: "391. It is 17 × 23, so it is no prime.") }, "OpenRouter"),
            (question, { .notAnswered(id: $0, why: .offline) }, "OpenRouter"),
            (question, { .notAnswered(id: $0, why: .tooSlow) }, "OpenRouter"),
            (question, nil, nil),
        ]
        let timer = HelperSample()
        timer.say("Set a pasta timer for 9 minutes")
        timer.now += 9 * 60_000
        let alerts = [timer.view().alert].compactMap(\.self) + said.compactMap { words, done, service in
            let sample = HelperSample()
            sample.news("waiting", 0)
            sample.news("waiting", 3)
            sample.agenda("9:52", day)
            sample.say(words, done, service: service)
            return sample.view().alert
        }
        for (name, notch) in [("cards", nil), ("cards-notch", CGSize(width: 200, height: 38))] as [(String, CGSize?)] {
            try writePair(to: folder, name: name, size: CGSize(width: notch == nil ? 1780 : 1400, height: 1500)) {
                ZStack {
                    Onset.desktop
                    HStack(alignment: .top, spacing: Space.section) {
                        ForEach(0..<3, id: \.self) { column in
                            VStack(spacing: Space.section) {
                                ForEach(alerts.indices.filter { $0 % 3 == column }, id: \.self) { index in
                                    let alert = alerts[index]
                                    let bar = BarPicture(.alert(alert), words: alert.mark == .asking ? question : "")
                                    if let notch { bar.around(notch).fixedSize() } else { bar.floating }
                                }
                            }
                        }
                    }
                }.onset(store)
            }
        }

        store.section = .buddy
        let services = [ProviderConfig(id: "a", name: "OpenRouter", kind: .openAiCompatible(baseUrl: "https://openrouter.ai/api/v1", model: "m", key: nil)),
                        ProviderConfig(id: "b", name: "Groq", kind: .openAiCompatible(baseUrl: "https://api.groq.com/openai/v1", model: "m", key: nil))]
        let before = store.settings
        // A Mac with none of the programs.
        let sample = HelperSample(nil)
        client.helper = HelperState(view: sample.view())
        client.helper.connections = sample.desk.connections(around: FfiConnectionsAround(support: .ready, calendar: nil, reminders: nil, grok: false, grokAnswers: false, grokBot: false))
        for (name, count, on, answers) in [("off", 0, false, nil), ("no-service", 0, true, nil), ("service-off", 1, true, nil),
                                           ("service-on", 1, true, "a"), ("services", 2, true, "b")] as [(String, Int, Bool, ProviderId?)] {
            store.update {
                $0.providers = Array(services.prefix(count))
                ($0.helper.talk, $0.helper.answers) = (on, answers)
            }
            let size = CGSize(width: LayoutSize.window.width, height: 900)
            try writePair(to: folder, name: "settings-" + name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                ZStack { if wallpaper == nil { Onset.desktop }; Workspace().windowProof(size) }.onset(store).environment(\.appearsActive, true)
            }
        }
        // From "Connect ChatGPT…" to the first question.
        store.update { ($0.providers, $0.helper.talk, $0.helper.answers) = ([], true, nil) }
        for state in [FfiChatGptState.signedOut, .connected(planUse: true)] {
            client.chatgpt = ChatGptStatus(state: state, email: nil, knowsAccount: state != .signedOut, limitReached: false, problem: nil)
            store.chatgpt = client.chatgpt
            if state != .signedOut { store.update { $0.providers = [ProviderConfig(id: .chatgpt, name: "ChatGPT", kind: .chatGpt(model: "m", key: "sample"))] } }
            try writePair(to: folder, name: state == .signedOut ? "answers-connect" : "answers-connected") {
                ZStack { if wallpaper == nil { Onset.desktop }; ChatGptSheet(answers: true).windowSurface() }.onset(store).environment(\.appearsActive, true)
            }
        }
        store.chatgpt = nil
        // The web search, from the key to a key that is not taken.
        store.update { ($0.providers, $0.helper.talk, $0.helper.answers) = (Array(services.prefix(1)), true, "a") }
        for (name, key, verdict) in [("off", nil, nil), ("on", .fine, nil), ("refused", .refused, .badKey(detail: "Invalid API key."))] as [(String, FfiSearchKey?, ConnectionVerdict?)] {
            if key == nil { client.disconnectSearch() } else { client.connectSearch(key: "") }
            client.helper.connections = sample.desk.connections(around: FfiConnectionsAround(support: .ready, calendar: nil, reminders: nil, grok: false, grokAnswers: false, grokBot: false, search: key))
            store.reload()
            let size = CGSize(width: LayoutSize.window.width, height: 900)
            try writePair(to: folder, name: "search-" + name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                ZStack { if wallpaper == nil { Onset.desktop }; Workspace().windowProof(size) }.onset(store).environment(\.appearsActive, true)
            }
            try writePair(to: folder, name: "search-sheet-" + name) {
                ZStack { if wallpaper == nil { Onset.desktop }; SearchSheet(example: verdict).windowSurface() }.onset(store).environment(\.appearsActive, true)
            }
        }
        client.disconnectSearch()
        store.update { $0 = before }
        client.helper = HelperState()
    }

    /// The tools of Buddy, from none to a connected one.
    private static func toolScenes(to folder: URL, _ store: Store) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let client = store.engine as? MockEngineClient else { return }
        store.section = .buddy
        store.update {
            $0.providers = [ProviderConfig(id: "a", name: "OpenRouter", kind: .openAiCompatible(baseUrl: "https://openrouter.ai/api/v1", model: "m", key: nil))]
            ($0.helper.talk, $0.helper.answers) = (true, "a")
        }
        func page(_ name: String) throws {
            let size = CGSize(width: LayoutSize.window.width, height: GlassToken.fullBuddy + LayoutSize.header)
            try writePair(to: folder, name: name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                ZStack { if wallpaper == nil { Onset.desktop }; Workspace().windowProof(size) }.onset(store).environment(\.appearsActive, true)
            }
        }
        func sheet(_ name: String, _ sheet: ToolSheet) throws {
            try writePair(to: folder, name: name) {
                ZStack { if wallpaper == nil { Onset.desktop }; sheet.windowSurface() }.onset(store).environment(\.appearsActive, true)
            }
        }
        try page("page-none")
        try sheet("add", ToolSheet(id: nil))
        try sheet("add-command", ToolSheet(id: nil, reach: "npx -y @example/flights"))
        try sheet("add-refused", ToolSheet(id: nil, reach: "https://flights.example.com/mcp", found: FfiToolLook(trouble: "It wants a key. Enter the one that its maker gave you.", tools: [])))
        let id = client.addTool(FfiNewTool(name: "Google Flights", reach: "https://flights.example.com/mcp", keyName: "", key: ""), allowed: ["search_flights", "compare_days"])
        _ = client.addTool(FfiNewTool(name: "Recipes", reach: "npx -y @example/recipes", keyName: "", key: ""), allowed: ["search_flights"])
        client.tools[1].line = "Find recipes"
        client.tools[1].isOn = false
        store.reload()
        try page("page")
        try sheet("connected", ToolSheet(id: id, found: client.toolLook))
        try sheet("connected-trouble", ToolSheet(id: id, found: FfiToolLook(trouble: "The server cannot be reached. Check the address and your connection.", tools: [])))
    }

    /// Everything the app shows about the calendar and the reminders.
    private static func agendaScenes(to folder: URL, _ store: Store) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let client = store.engine as? MockEngineClient else { return }
        typealias Sample = AgendaSample
        let long = "Quarterly planning with everybody from design, sales and support, and the new office"
        func shown(_ clock: String, _ items: AgendaItems, twelve: Bool = false, then: (HelperSample) -> Void = { _ in }) -> [HelperAlert] {
            let sample = HelperSample(nil)
            sample.agenda(clock, items, twelveHours: twelve)
            _ = sample.view()
            then(sample)
            return [sample.view().alert].compactMap(\.self)
        }
        let flight = AgendaItems(events: [Sample.event(1, "7:10", "Flight to Lisbon")])
        let review = AgendaItems(events: [Sample.event(0, "10:00", "Design review", call: true)])
        let three = AgendaItems(reminders: ["Pay rent", "Water the plants", "Send the form back"].map { Sample.reminder(nil, $0) })
        let alerts = shown("9:50", review)
            + shown("9:30", AgendaItems(events: [Sample.event(0, "10:00", "Dentist", place: "12 Main Street")]))
            + shown("21:00", flight, twelve: true)
            + shown("10:10", AgendaItems(events: [Sample.event(0, "14:10", "Flight to Lisbon")]))
            + shown("14:00", AgendaItems(reminders: [Sample.reminder("14:00", "Call the bank")]))
            + shown("8:00", three)
            + shown("9:50", AgendaItems(events: [Sample.event(0, "10:00", long, place: "The large room on the third floor of the new building, 200 Long Avenue, behind the station")]))
            + shown("9:50", review) { $0.stopKind() }
        for (name, notch) in [("cards", nil), ("cards-notch", CGSize(width: 200, height: 38))] as [(String, CGSize?)] {
            try writePair(to: folder, name: name, size: CGSize(width: 1000, height: 640)) {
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

        let day = AgendaItems(events: [Sample.event(0, "10:00", "Design review", call: true), Sample.event(1, "7:10", "Flight to Lisbon"),
                                       Sample.event(0, "15:30", long)],
                              reminders: [Sample.reminder("14:00", "Call the bank")])
        for (name, threads, items) in [("menu-one", 0, review), ("menu-three", 0, day), ("menu-with-threads", 4, day)] {
            let sample = HelperSample()
            for thread in 0..<threads { sample.news("waiting", thread) }
            sample.agenda("9:52", items)
            client.helper = HelperState(view: sample.view())
            try writePair(to: folder, name: name) {
                ZStack { if wallpaper == nil { Onset.desktop }; MenuPopover(open: { _ in }, setup: {}, demo: {}).windowSurface() }.onset(store).environment(\.appearsActive, true)
            }
        }

        store.section = .buddy
        for (name, calendar, reminders) in [
            ("off", nil, nil), ("on", .granted, .granted), ("refused", .limited, .refused), ("asking", .asking, .unasked),
        ] as [(String, AgendaAccess?, AgendaAccess?)] {
            store.update { ($0.helper.calendar, $0.helper.reminders) = (calendar != nil, reminders != nil) }
            client.helper = HelperState(view: HelperSample(nil).view(), calendar: calendar, reminders: reminders)
            let size = CGSize(width: LayoutSize.window.width, height: 1400)
            try writePair(to: folder, name: "settings-" + name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                ZStack { if wallpaper == nil { Onset.desktop }; Workspace().windowProof(size) }.onset(store).environment(\.appearsActive, true)
            }
        }
        store.update { ($0.helper.calendar, $0.helper.reminders) = (false, false) }
        client.helper = HelperState()
    }

    /// Everything the app shows about the threads of T3 Code.
    private static func helperScenes(to folder: URL, _ store: Store) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let client = store.engine as? MockEngineClient else { return }
        func shows(_ sample: HelperSample, _ support: HelperState.Support = .ready) {
            client.helper = HelperState(support: support, view: sample.view())
        }
        func picture(_ name: String, @ViewBuilder _ view: () -> some View) throws {
            try writePair(to: folder, name: name) {
                ZStack { if wallpaper == nil { Onset.desktop }; view().windowSurface() }.onset(store).environment(\.appearsActive, true)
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
        store.section = .buddy
        func settings(_ name: String) throws {
            let size = CGSize(width: LayoutSize.window.width, height: 1200)
            try writePair(to: folder, name: "settings-" + name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                ZStack { if wallpaper == nil { Onset.desktop }; Workspace().windowProof(size) }.onset(store).environment(\.appearsActive, true)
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
            if event == "connected" { try picture("machines") { MachineSheet() } }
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
