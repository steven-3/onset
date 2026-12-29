import Foundation
import InflectCore
import ServiceManagement

final class MockEngineClient: EngineClient {
    let isDemo: Bool
    func shutdown() {}
    /// Says no to macOS, and the panes that were opened.
    var refuses = false
    private(set) var openedSettings: [PermissionKind] = []
    func openSettings(_ kind: PermissionKind) { openedSettings.append(kind) }
    var observer: ((EngineEvent) -> Void)?
    var status = EngineStatus.ready { didSet { observer?(.statusChanged(status)) } }
    var settings = Settings(
        hotkey: HotkeyBinding(modifiers: [.option], key: "Space"),
        speechModel: "cohere-transcribe-2.0-nano",
        modes: [
            Mode(id: "casual", name: "Casual", kind: .casual),
            Mode(id: "clean", name: "Clean", kind: .clean, polish: .llm("local")),
            Mode(id: "professional", name: "Professional", kind: .professional, polish: .llm("local")),
            Mode(id: "prompt", name: "Prompt", kind: .prompt, polish: .rules),
            Mode(id: "meeting", name: "Meeting notes", kind: .custom(instructions:
                "Turn my notes into short action items. Start each item with a verb. Keep names, owners and due dates exactly as I said them. If I didn’t mention a deadline, leave it out."), polish: .llm("local"))
        ],
        history: HistoryPolicy(retentionDays: 7)
    )
    var vocabulary = [
        VocabEntry(term: "NoteSector", heardAs: ["note secret", "note sektor"], source: .learned),
        VocabEntry(term: "Onset", heardAs: ["on set"], source: .learned),
        VocabEntry(term: "Hugging Face", heardAs: ["hugging phase"]),
        VocabEntry(term: "SwiftUI", heardAs: ["swift you eye", "swift UI"]),
        VocabEntry(term: "Ollama", heardAs: ["oh llama"], source: .learned),
        VocabEntry(term: "macOS", heardAs: ["mac oh ess"])
    ]
    var entries: [HistoryEntry] = {
        let day = Calendar.current.startOfDay(for: Date())
        let ids = ["Notes": "com.apple.Notes", "Messages": "com.apple.MobileSMS", "Mail": "com.apple.mail"]
        func entry(_ minutes: Int, _ app: String, _ text: String, _ seconds: UInt32,
                   _ mode: ModeId = "clean", raw: String? = nil) -> HistoryEntry {
            let date = Calendar.current.date(byAdding: .minute, value: minutes, to: day) ?? day
            return HistoryEntry(createdAt: UInt64(date.timeIntervalSince1970 * 1000), rawText: raw ?? text,
                                finalText: text, mode: mode, model: "cohere-transcribe-2.0-nano", app: AppContext(bundleId: ids[app], appName: app),
                                audioMs: seconds * 1000)
        }
        return [
            entry(642, "Notes", "Send me the note secret report before our call.", 6,
                  raw: "Um, send me the note secret report before, uh, before our call."),
            entry(618, "Messages", "Could we meet at two instead?", 4),
            entry(593, "Mail", "Thanks for the proposal. I’ll send my edits by Friday afternoon.", 12, "professional"),
            entry(-396, "Notes", "I’ll pick up coffee on my way.", 3, "raw")
        ]
    }()
    var catalog: [ModelSpec] = [
        .init(id: "cohere-transcribe-2.0-nano", kind: .speech, name: "Cohere Transcribe 2 Nano",
              source: .huggingFace(repo: "CohereLabs/cohere-transcribe-2-nano", revision: "main", filename: "model.gguf"),
              sizeBytes: 528_000_000, license: "Apache 2.0",
              languages: ["en","es","fr","de","it","pt","nl","pl","el","ar","ja","ko","zh","vi"],
              capabilities: .init(vocabularyHints: false, wordTimings: true, streaming: false)),
        .init(id: "parakeet-unified-en-0.6b", kind: .speech, name: "Parakeet Unified English",
              source: .huggingFace(repo: "nvidia/parakeet-unified-en", revision: "main", filename: "model.gguf"),
              sizeBytes: 731_000_000, license: "License", languages: ["en"]),
        .init(id: "cohere-transcribe-2.0", kind: .speech, name: "Cohere Transcribe 2",
              source: .huggingFace(repo: "CohereLabs/cohere-transcribe-2", revision: "main", filename: "model.gguf"),
              sizeBytes: 2_350_000_000, license: "License", languages: []),
        .init(id: "whisper-large-v3-turbo", kind: .speech, name: "Whisper large-v3-turbo",
              source: .huggingFace(repo: "openai/whisper-large-v3-turbo", revision: "main", filename: "model.gguf"),
              sizeBytes: 886_000_000, license: "MIT", languages: []),
        .init(id: "qwen", kind: .llm, name: "Qwen2.5 1.5B Instruct",
              source: .huggingFace(repo: "Qwen/Qwen2.5-1.5B-Instruct-GGUF", revision: "main", filename: "model.gguf"),
              sizeBytes: 1_120_000_000, license: "Apache 2.0", languages: []),
        MockEngineClient.speakerModel
    ]
    private static let speakerModel = ModelSpec(
        id: ModelId(ownVoiceAbout(on: false, model: nil, installed: []).modelId), kind: .speaker, name: "Nemotron 3 Diarization",
        source: .huggingFace(repo: "handy-computer/Nemotron-3-Diarization-gguf", revision: "main", filename: "model.gguf"),
        sizeBytes: 109_000_000, license: "OpenMDW 1.1", languages: [])
    var installed: [InstalledModel] = []
    var permissions: [PermissionKind: PermissionState] = [.microphone: .granted, .accessibility: .granted]
    var microphones = [
        AudioDevice(id: "internal", name: "MacBook Pro Microphone", isDefault: true),
        AudioDevice(id: "external", name: "Studio Display Microphone", isDefault: false)
    ]
    var failNextDownload = false
    var buildInfo = BuildInfo(version: "0.1.0", build: 0, channel: .dev, isDev: true)
    var updateState = UpdateState.idle { didSet { observer?(.updateStateChanged(updateState)) } }
    var onCheckForUpdates: (() -> Void)?
    var onApplyUpdate: (() -> Void)?
    var helper = HelperState() { didSet { observer?(.helperChanged(helper)) } }
    /// Everything asked of the helper, which the demo does not have.
    var helperRequests: [HelperRequest] = []
    func askHelper(_ request: HelperRequest) { helperRequests.append(request) }
    var helperTold: [HelperTold] = []
    /// What was before the cursor in Buddy's field, each time it changed.
    private(set) var ownFields: [String?] = []
    func ownField(_ beforeCursor: String?) { ownFields.append(beforeCursor) }
    /// How often the live chat heard of the user, and how often it was given up.
    private(set) var signsOfLife = 0
    private(set) var cancelled = 0
    func chatGoesOn() { signsOfLife += 1 }
    func saveHelperTold(_ told: [HelperTold]) { helperTold = told }
    var helperTimers: [HelperTimer] = []
    func saveHelperTimers(_ timers: [HelperTimer]) { helperTimers = timers }
    /// What a made-up service answers, and what it was asked.
    var answer: @MainActor (UInt64) async -> FfiTalkDone = { .notAnswered(id: $0, why: .off) }
    private(set) var questions: [String] = []
    /// Whether each of them may be answered with a search of the web.
    private(set) var searches: [Bool] = []
    /// What comes of the answer before all of it.
    var answerParts: [String] = []
    /// What a made-up tool would do before the answer, and the clicks that let it. Without one there is no answer.
    var toolOffer: FfiToolOffer?
    private(set) var allowedTools: [UInt64] = []
    func allowTool(_ number: UInt64) { allowedTools.append(number) }
    func answer(_ question: FfiThreadQuestion, desk: FfiHelperDesk, offer: @escaping @MainActor @Sendable (FfiToolOffer) -> Void, part: @escaping @MainActor @Sendable (String) -> Void) async -> FfiTalkDone {
        questions.append(question.user)
        searches.append(question.search != nil)
        answerParts.forEach(part)
        if let toolOffer {
            offer(toolOffer)
            while !allowedTools.contains(toolOffer.number) {
                if self.toolOffer != toolOffer { return .notAnswered(id: question.id, why: .noClick) }
                try? await Task.sleep(for: .milliseconds(20))
            }
        }
        return await answer(question.id)
    }
    /// What made-up services find, and what was looked up.
    var found: @MainActor (FfiLook) async -> FfiFound = { _ in .failed(.offline) }
    private(set) var looks: [FfiLook] = []
    func look(_ id: UInt64, of: FfiLook, desk: FfiHelperDesk) async -> FfiTalkDone {
        looks.append(of)
        return .looked(id: id, found: await found(of))
    }
    /// The bytes of each made-up picture.
    var pictures: [String: Data] = [:]
    func picture(_ id: UInt64, image: String, desk: FfiHelperDesk) async -> Data? { pictures[image] }
    /// What is selected in a made-up app, and the texts that took its place.
    var selected = FfiSelected.nothing
    private(set) var replaced: [String] = []
    func selection() async -> FfiSelected { selected }
    func replaceSelection(place: String, old: String, text: String) async -> FfiReplaced {
        guard case .text(let now) = selected, now.place == place, now.text == old else { return .moved }
        replaced.append(text)
        selected = .nothing
        return .yes
    }
    func saveWeatherPlace(_ place: String?) { settings.helper.weatherPlace = place }
    func turn(_ setting: String, on: Bool) {
        let paths: [String: WritableKeyPath<HelperChoice, Bool>] = [
            "helper.events": \.events, "helper.flights": \.flights, "helper.evening": \.evening, "helper.due": \.due, "helper.today": \.today, "helper.brief": \.brief,
            "helper.read_window": \.readWindow,
        ]
        if let path = paths[setting] { settings.helper[keyPath: path] = on }
    }
    private var downloads: [ModelId: Task<Void, Never>] = [:]
    private var session: Task<Void, Never>?
    private(set) var paused = false
    /// What Auto chose for the dictation under way.
    private var chosen: StyleChoice?

    init(setup: Bool = false, isDemo: Bool = true) {
        self.isDemo = isDemo
        catalog[0].recommended = true
        settings.launchAtLogin = SMAppService.mainApp.status == .enabled
        if setup {
            permissions = [:]
            installed = []
            settings.speechModel = nil
            status = .needsPermission(.microphone)
            entries = []
        } else {
            install(catalog[0])
        }
    }

    func updateSettings(_ settings: Settings) {
        let turnedOn = settings.ownVoice && !self.settings.ownVoice
        self.settings = settings
        // As the engine: the model comes when the setting is turned on, and stops when it goes off.
        if turnedOn { try? download(Self.speakerModel) }
        if !settings.ownVoice { cancelDownload(Self.speakerModel.id) }
    }
    /// The app the demo dictates into.
    var front = AppContext(bundleId: "com.apple.Notes", appName: "Notes")
    /// As the engine: the core chooses, from the app in front.
    var autoChoiceHere: StyleChoice {
        autoChoice(settings: settings.record, app: FfiAppContext(bundleId: front.bundleId, appName: front.appName,
            windowTitle: front.windowTitle, isSecureField: front.isSecureField))
    }
    func autoHere() async -> StyleChoice { autoChoiceHere }
    func createMode(_ mode: Mode) { settings.modes.append(mode) }
    func updateMode(_ mode: Mode) {
        settings.modes = settings.modes.map { $0.id == mode.id ? mode : $0 }
    }
    func deleteMode(_ id: ModeId) {
        settings.modes.removeAll { $0.id == id }
        if settings.mode == id { settings.mode = "clean" }
        if settings.modeForOtherApps == id { settings.modeForOtherApps = nil }
    }
    func createWord(_ entry: VocabEntry) { vocabulary.insert(entry, at: 0) }
    func updateWord(_ entry: VocabEntry) {
        vocabulary = vocabulary.map { $0.id == entry.id ? entry : $0 }
    }
    func deleteWord(_ id: VocabId) { vocabulary.removeAll { $0.id == id } }
    func learnCorrection(_ id: HistoryId, heard: String, replacement: String) -> VocabEntry {
        if let i = vocabulary.firstIndex(where: { $0.term == replacement }) {
            if !vocabulary[i].heardAs.contains(heard) { vocabulary[i].heardAs.append(heard) }
            return vocabulary[i]
        }
        let word = VocabEntry(term: replacement, heardAs: [heard], source: .learned)
        createWord(word)
        return word
    }
    func undoLearned(_ word: LearnedWord) {
        guard let i = vocabulary.firstIndex(where: { $0.id.value == word.entryId }) else { return }
        if word.created { vocabulary.remove(at: i) } else { vocabulary[i].heardAs.removeAll { $0 == word.heard } }
    }
    func models() -> (catalog: [ModelSpec], installed: [InstalledModel], diskBytes: UInt64) {
        (catalog, installed, installed.reduce(0) { $0 + $1.sizeBytes })
    }

    /// Every History request, so a check can see what was fetched.
    var historyRequests: [(search: String, before: HistoryId?, limit: Int?)] = []
    func history(search: String, before: HistoryId?, limit: Int?) -> [HistoryEntry] {
        historyRequests.append((search, before, limit))
        // As the engine: a cursor on a missing dictation finds nothing older.
        let start = before.map { id in entries.firstIndex { $0.id == id }.map { $0 + 1 } ?? entries.count } ?? 0
        let older = entries[start...]
        let found = older.filter { search.isEmpty || $0.finalText.localizedStandardContains(search) || $0.rawText.localizedStandardContains(search) }
        return limit.map { Array(found.prefix($0)) } ?? found
    }
    var failsToDelete = false
    func deleteHistory(_ id: HistoryId) throws {
        if failsToDelete { throw EngineFailure(message: "The disk is full.") }
        entries.removeAll { $0.id == id }
    }
    func clearHistory() { entries.removeAll() }

    func install(_ model: ModelSpec) {
        installed.append(InstalledModel(spec: model, path: "\(model.id.value).gguf", sizeBytes: model.sizeBytes,
                                        installedAt: UInt64(Date().timeIntervalSince1970)))
    }

    func download(_ model: ModelSpec) throws {
        let id = model.id
        if !catalog.contains(where: { $0.id == id }) { catalog.append(model) }
        guard downloads[id] == nil, !installed.contains(where: { $0.spec.id == id }) else { return }
        let fail = failNextDownload
        failNextDownload = false
        downloads[id] = Task {
            defer { if !Task.isCancelled { downloads[id] = nil } }
            for i in 0...50 {
                if Task.isCancelled { return }
                let interrupted = fail && i == 31
                if i == 50 { install(model) }
                let phase: DownloadPhase = interrupted ? .failed(message: "Check your internet connection, then try again.")
                    : i == 50 ? .completed : .downloading
                observer?(.downloadProgress(.init(modelId: id, downloadedBytes: model.sizeBytes * UInt64(i) / 50,
                                                   totalBytes: model.sizeBytes, phase: phase)))
                if interrupted || i == 50 { return }
                try? await Task.sleep(for: .milliseconds(85))
            }
        }
    }
    func cancelDownload(_ id: ModelId) { downloads.removeValue(forKey: id)?.cancel() }
    func deleteModel(_ id: ModelId) {
        installed.removeAll { $0.spec.id == id }
        if id == Self.speakerModel.id { settings.ownVoice = false }
        if settings.speechModel == id {
            settings.speechModel = nil
            status = .noModel
        }
    }
    func lookup(_ link: String) async throws -> [ModelCandidate] {
        guard let url = URL(string: link), url.pathComponents.count >= 3 else { throw URLError(.badURL) }
        return [ModelCandidate(repo: url.pathComponents[1...2].joined(separator: "/"), revision: "main",
                               filename: "model.gguf", sizeBytes: 886_000_000, sha256: nil,
                               downloadUrl: link, license: "License", languages: [])]
    }
    func inspect(_ file: ModelCandidate, kind: ModelKind) async -> ModelSpec {
        ModelSpec(id: ModelId(), kind: kind, name: file.repo,
                  source: .huggingFace(repo: file.repo, revision: file.revision, filename: file.filename),
                  sizeBytes: file.sizeBytes, license: file.license, languages: [])
    }
    func searchModels(_ query: String) async -> [String] { [] }
    func importModel(_ path: String) async throws -> ModelKind { throw CocoaError(.featureUnsupported) }

    func selectModel(_ id: ModelId) throws {
        guard installed.contains(where: { $0.spec.id == id }) else { throw CocoaError(.fileNoSuchFile) }
        settings.speechModel = id
        status = .ready
    }
    func createProvider(_ provider: ProviderConfig) { settings.providers.append(provider) }
    func updateProvider(_ provider: ProviderConfig) {
        settings.providers = settings.providers.map { $0.id == provider.id ? provider : $0 }
    }
    func deleteProvider(_ id: ProviderId) {
        settings.providers.removeAll { $0.id == id }
        if settings.fixSlips == id { settings.fixSlips = nil }
        for i in settings.modes.indices where settings.modes[i].polish == .llm(id) {
            settings.modes[i].polish = .rules
        }
    }
    func testConnection(_ id: ProviderId) async throws -> ConnectionVerdict {
        try await Task.sleep(for: .milliseconds(350))
        return id == "custom" ? .unreachable(detail: "Check the endpoint URL and try again.") : .works
    }
    func saveAPIKey(_ key: String, for ref: SecretRef) {}
    /// What a made-up Parallel says to the key.
    var searchVerdict = ConnectionVerdict.works
    func connectSearch(key: String) { settings.helper.webSearch = "parallel" }
    func disconnectSearch() { settings.helper.webSearch = nil }
    func testSearch() async -> ConnectionVerdict { searchVerdict }
    var tools: [FfiToolServer] = []
    /// What a made-up server answers.
    var toolLook = FfiToolLook(trouble: nil, tools: [
        FfiToolRow(name: "search_flights", title: "Search flights", about: "Flights between two airports on a day, with prices.", canUse: true),
        FfiToolRow(name: "compare_days", title: "Compare days", about: "The lowest price for each day of a month.", canUse: true),
        FfiToolRow(name: "book_flight", title: "Book flight", about: "Books a seat.", canUse: true, asks: true)
    ])
    /// What was typed for the last one that was added.
    private(set) var newTool: FfiNewTool?
    func lookAtTool(_ new: FfiNewTool) async -> FfiToolLook { toolLook }
    func addTool(_ new: FfiNewTool, allowed: [String]) -> String {
        newTool = new
        let place = URL(string: new.reach)?.host ?? new.reach
        let name = new.name.isEmpty ? place : new.name
        tools.append(FfiToolServer(id: name, name: name, place: place, isOn: true, line: toolLine(allowed), allowed: allowed))
        return name
    }
    func changeTool(_ id: String, isOn: Bool, allowed: [String]) {
        guard let at = tools.firstIndex(where: { $0.id == id }) else { return }
        (tools[at].isOn, tools[at].allowed, tools[at].line) = (isOn, allowed, toolLine(allowed))
    }
    func removeTool(_ id: String) { tools.removeAll { $0.id == id } }
    func testTool(_ id: String) async -> FfiToolLook { toolLook }
    private func toolLine(_ allowed: [String]) -> String {
        let titles = toolLook.tools.filter { allowed.contains($0.name) }.map(\.title)
        return (titles.prefix(1) + titles.dropFirst().map { $0.lowercased() }).formatted(.list(type: .and).locale(Locale(identifier: "en_US")))
    }
    var chatgpt = ChatGptStatus(state: .signedOut, email: nil, knowsAccount: false, limitReached: false, problem: nil)
    func chatgptStatus() async -> ChatGptStatus { chatgpt }
    /// Opens no browser. A check sets how it goes on.
    func startChatgptSignIn(anotherAccount: Bool) async -> String {
        chatgpt.state = .waitingForBrowser
        return ""
    }
    func cancelChatgptSignIn() async { chatgpt.state = .signedOut }
    func disconnectChatgpt() async -> Bool {
        chatgpt.state = .signedOut
        deleteProvider("chatgpt")
        return true
    }
    func polish(_ text: String, mode: ModeId) async -> PreviewResult {
        PreviewResult(text: text, fallback: "Demo mode does not run a model.")
    }

    func check(_ permission: PermissionKind) -> PermissionState { permissions[permission] ?? .notDetermined }
    func request(_ permission: PermissionKind) async -> PermissionState {
        if refuses {
            permissions[permission] = .denied
            return .denied
        }
        permissions[permission] = .granted
        let access: PermissionKind = settings.paste.pasteAtCursor || check(.accessibility) == .granted ? .accessibility : .inputMonitoring
        if let missing = [PermissionKind.microphone, access].first(where: { check($0) != .granted }) {
            status = .needsPermission(missing)
        } else {
            status = settings.speechModel == nil ? .noModel : .ready
        }
        return .granted
    }
    func setPaused(_ paused: Bool) { self.paused = paused }
    /// Takes the place of the permissions above, for a check of what happens while macOS is asked.
    var slowRead: (() async throws -> Access)?
    func readAccess() async throws -> Access { try await slowRead?() ?? accessHere() }
    /// How often the shortcut was turned on.
    private(set) var armed = 0
    func armHotkey() async throws { armed += 1; setPaused(false) }
    func beginDictation(_ trigger: RecordingTrigger) throws {
        guard !paused, status == .ready else { throw CocoaError(.userCancelled) }
        status = .recording(trigger)
        chosen = settings.picked == .auto ? autoChoiceHere : nil
        if let chosen { observer?(.styleChosen(chosen)) }
        session = Task {
            var index = 0
            while !Task.isCancelled {
                let rms = 0.45 + 0.35 * sin(Float(index) * 0.8)
                observer?(.audioLevel(AudioLevel(rms: rms, peak: rms + 0.1)))
                if index == 5 { observer?(.partialText("See you")) }
                index += 1
                try? await Task.sleep(for: .milliseconds(60))
            }
        }
    }
    func endDictation() {
        guard case .recording = status else { return }
        session?.cancel()
        status = .transcribing
        session = Task {
            try? await Task.sleep(for: .milliseconds(570))
            guard !Task.isCancelled else { return }
            let entry = HistoryEntry(createdAt: UInt64(Date().timeIntervalSince1970 * 1000),
                                      rawText: "see you this afternoon", finalText: "See you this afternoon.",
                                      mode: chosen.map { ModeId($0.modeId) } ?? settings.mode, model: settings.speechModel ?? "cohere-transcribe-2.0-nano",
                                      app: front, audioMs: 3000, style: chosen?.style)
            if settings.history.enabled { entries.insert(entry, at: 0) }
            observer?(.dictationFinished(entry))
            status = .ready
        }
    }
    func cancelDictation() {
        cancelled += 1
        session?.cancel()
        session = nil
        status = .ready
    }
    func logHotkeyArmState(_ state: HotkeyArmState, reason: String?) {}
    func checkForUpdates() {
        if let onCheckForUpdates { onCheckForUpdates(); return }
        updateState = .upToDate
    }
    func applyUpdate() {
        onApplyUpdate?()
    }
}

extension EngineClient {
    func playDemo() {
        guard isDemo else { return }
        Task {
            do {
                try await Task.sleep(for: .milliseconds(450))
                try beginDictation(.hold)
                try await Task.sleep(for: .seconds(2))
                if status == .recording(.hold) { try endDictation() }
            } catch { observer?(.error(error.userMessage)) }
        }
    }
}
