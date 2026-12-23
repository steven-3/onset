import AppKit
import InflectCore
import Observation
import ServiceManagement

enum Correction: Equatable {
    case correction(HistoryId, heard: String, replacement: String)
    case remembered(String)
}

@Observable final class Store {
    var section = SectionName.history
    var tab = SettingsTab.general
    /// The group of Models to show, set by whoever opens the page and cleared by it.
    var modelKind: ModelKind?
    var sidebar = true
    /// Set by the menu and cleared by the view that acts on it.
    var findInHistory = false
    var showUpdates = false
    let engine: any EngineClient
    private(set) var settings: Settings
    /// The newest dictations, one page at a time, so a long History costs the same to show as a short one.
    /// An older page is fetched from where the list ends, and a reload keeps the older pages shown.
    private(set) var history: [HistoryEntry] = []
    private(set) var hasOlderHistory = false
    static let historyPage = 200
    /// The dictations a History search found, paged the same way.
    private(set) var searchQuery = ""
    private(set) var searchResults: [HistoryEntry] = []
    private(set) var searchHasOlder = false
    private(set) var vocabulary: [VocabEntry] = []
    private(set) var installed: [InstalledModel] = []
    private(set) var catalog: [ModelSpec] = []
    private(set) var diskBytes: UInt64 = 0
    private(set) var microphones: [AudioDevice] = []
    private var recordingShortcut = false
    @ObservationIgnored private var recorderWatch: [NSObjectProtocol] = []
    private(set) var status: EngineStatus
    private(set) var paused = false
    private(set) var permissions: [PermissionKind: PermissionState] = [:]
    private(set) var progress: [ModelId: DownloadProgress] = [:]
    private(set) var lastEntry: HistoryEntry?
    let buildInfo: BuildInfo
    private(set) var updateState: UpdateState
    private var languageModelOfferDismissed = false
    private static let offerDismissedKey = "DismissedLanguageModelOffer"
    func showHint() {
        do { try (engine as? PanelClient)?.connection.perform(.showHint) }
        catch { self.error = error.userMessage }
    }
    private(set) var level: Float = 0
    var error: String?
    var hud: Correction? { didSet { if hud != oldValue { onIndicatorChange?() } } }
    @ObservationIgnored var onIndicatorChange: (() -> Void)?
    @ObservationIgnored private var dismissal: Task<Void, Never>?
    @ObservationIgnored private var undoCorrection: (() -> Void)?

    init(_ engine: any EngineClient, paused: Bool = false) {
        self.paused = paused
        self.engine = engine
        settings = engine.settings
        status = engine.status
        buildInfo = engine.buildInfo
        updateState = engine.updateState
        languageModelOfferDismissed = usesOwnAccount && UserDefaults.standard.bool(forKey: Self.offerDismissedKey)
        engine.observer = { [weak self] event in self?.receive(event) }
        refreshPermissions()
        reload()
    }

    var currentMode: String { modeName(settings.mode) }
    var activeModel: ModelSpec? { installed.first { $0.spec.id == settings.speechModel }?.spec }
    var languageModels: [ModelSpec] { installed.map(\.spec).filter { $0.kind == .llm } }
    /// The language model in use. As the engine picks one when none is chosen.
    var languageModel: ModelSpec? {
        let models = languageModels
        if case let .localLlama(id) = settings.providers.first(where: { $0.id == "local" })?.kind,
           let chosen = models.first(where: { $0.id == id }) { return chosen }
        return models.first(where: \.recommended) ?? models.first
    }
    /// The language model to download when there is none.
    var missingLanguageModel: ModelSpec? {
        languageModels.isEmpty ? catalog.first { $0.kind == .llm && $0.recommended } : nil
    }
    /// The model to offer where the user did not ask for one: none is installed, and the selected
    /// mode or an app style that is on would use it.
    var languageModelOffer: ModelSpec? {
        guard !languageModelOfferDismissed, dictationBlocker == nil, let model = missingLanguageModel,
              let mode = settings.modes.first(where: { $0.id == settings.mode }),
              wantsLocalModel(selected: mode.record, styles: settings.appStyles) else { return nil }
        return model
    }
    func isDownloading(_ id: ModelId) -> Bool {
        switch progress[id]?.phase {
        case .none, .failed: false
        default: true
        }
    }
    func dismissLanguageModelOffer() {
        languageModelOfferDismissed = true
        if usesOwnAccount { UserDefaults.standard.set(true, forKey: Self.offerDismissedKey) }
    }
    var currentMic: String {
        let devices = microphones
        return (devices.first { $0.id == settings.micDevice } ?? devices.first { $0.isDefault })?.name ?? "System Default"
    }
    var ready: Bool { !paused && status == .ready }
    var dictationBlocker: String? {
        if paused { return "Resume Onset to use the shortcut." }
        switch status {
        case .needsPermission(let kind): return permissionHelp(kind)
        case .noModel: return "Choose a speech model to start."
        default: return nil
        }
    }
    var availability: String {
        if paused { return CoreCopy.statusPaused }
        return status.label
    }
    func modeName(_ id: ModeId) -> String {
        settings.modes.first { $0.id == id }?.name ?? Style.allCases.first { $0.modeId == id }?.name
            ?? (id == "raw" ? "Raw" : id.value)
    }
    var requiredPermissions: [PermissionKind] {
        if settings.paste.pasteAtCursor || permissions[.accessibility] == .granted { return [.microphone, .accessibility] }
        return [.microphone, .inputMonitoring]
    }
    func refreshPermissions() {
        if usesOwnAccount { settings.launchAtLogin = SMAppService.mainApp.status == .enabled }
        for kind in PermissionKind.allCases { permissions[kind] = engine.check(kind) }
        do {
            microphones = try engine.microphones
            if !engine.isDemo && !paused && !recordingShortcut && !CommandLine.arguments.contains("--verify-live") &&
                (permissions[.accessibility] == .granted || permissions[.inputMonitoring] == .granted) {
                try engine.setShortcutSuspended(false)
            }
            status = engine.status
        } catch { self.error = error.userMessage }
    }
    func permissionAction(_ kind: PermissionKind, includeName: Bool = false) -> String {
        if kind == .microphone && permissions[kind] != .denied { return "Allow microphone" }
        return includeName ? "Open \(kind.rawValue) in System Settings" : "Open System Settings"
    }
    func permissionHelp(_ kind: PermissionKind) -> String {
        if kind == .microphone && permissions[kind] != .denied {
            return "Choose Allow when macOS asks to use your microphone."
        }
        return "In System Settings, open Privacy & Security → \(kind.rawValue), then turn on Onset."
    }
    func request(_ kind: PermissionKind) async {
        do {
            if permissions[kind] != .denied || kind != .microphone {
                permissions[kind] = try await engine.request(kind)
            }
            if permissions[kind] != .granted { try engine.openSettings(kind) }
            refreshPermissions()
        } catch { self.error = error.userMessage }
    }
    /// The sheet that records a shortcut opened or closed. It hears keys only while Onset is in
    /// front, so with the sheet left open the shortcut works again in any other app.
    func setRecordingShortcut(_ value: Bool) {
        guard !engine.isDemo else { return }
        recorderWatch.forEach(NotificationCenter.default.removeObserver)
        recorderWatch = !value ? [] : [
            (NSApplication.didBecomeActiveNotification, true), (NSApplication.didResignActiveNotification, false)
        ].map { name, active in
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.suspendShortcut(active) }
            }
        }
        suspendShortcut(value)
    }
    private func suspendShortcut(_ value: Bool) {
        recordingShortcut = value
        if value {
            do { try engine.setShortcutSuspended(true) } catch { self.error = error.userMessage }
        } else {
            do { try engine.setShortcutSuspended(false) } catch { self.error = error.userMessage }
            refreshPermissions()
        }
    }
    func reload() {
        settings = engine.settings
        if usesOwnAccount { settings.launchAtLogin = SMAppService.mainApp.status == .enabled }
        do {
            vocabulary = try engine.vocabulary
            try loadHistory()
            try reloadModels()
        } catch { self.error = error.userMessage }
    }
    func showOlderHistory() {
        do { (history, hasOlderHistory) = try older(than: history, search: "") }
        catch { self.error = error.userMessage }
    }
    func search(_ query: String) {
        searchQuery = query
        do {
            if query.isEmpty { (searchResults, searchHasOlder) = ([], false) }
            else { (searchResults, searchHasOlder) = Self.refreshed([], hadOlder: false, newest: try newest(query)) }
        } catch { self.error = error.userMessage }
    }
    func showOlderSearchResults() {
        do { (searchResults, searchHasOlder) = try older(than: searchResults, search: searchQuery) }
        catch { self.error = error.userMessage }
    }
    /// Removes the dictation from the lists at once, the pages already shown included.
    func deleteHistory(_ id: HistoryId) {
        history.removeAll { $0.id == id }
        searchResults.removeAll { $0.id == id }
        perform { try $0.deleteHistory(id) }
    }
    private func loadHistory() throws {
        (history, hasOlderHistory) = Self.refreshed(history, hadOlder: hasOlderHistory, newest: try newest(""))
        if !searchQuery.isEmpty {
            (searchResults, searchHasOlder) = Self.refreshed(searchResults, hadOlder: searchHasOlder,
                                                             newest: try newest(searchQuery))
        }
    }
    /// The first page, with one entry more when there are older ones.
    private func newest(_ search: String) throws -> [HistoryEntry] {
        try engine.history(search: search, before: nil, limit: Self.historyPage + 1)
    }
    /// The page after `shown`, fetched from where it ends.
    private func older(than shown: [HistoryEntry], search: String) throws -> ([HistoryEntry], Bool) {
        guard let last = shown.last else { return (shown, false) }
        let page = try engine.history(search: search, before: last.id, limit: Self.historyPage + 1)
        if page.isEmpty {
            // The last row shown was deleted elsewhere, and a cursor on it finds nothing. Read from the start.
            let count = shown.count + Self.historyPage
            let all = try engine.history(search: search, before: nil, limit: count + 1)
            return (Array(all.prefix(count)), all.count > count)
        }
        return (shown + page.prefix(Self.historyPage), page.count > Self.historyPage)
    }
    /// The first page as it is now, followed by the older pages already shown from where it ends,
    /// so a new dictation never pushes a shown one out.
    private static func refreshed(_ shown: [HistoryEntry], hadOlder: Bool,
                                  newest page: [HistoryEntry]) -> ([HistoryEntry], Bool) {
        let newest = Array(page.prefix(historyPage))
        let more = page.count > historyPage
        guard more, let end = newest.last, let index = shown.firstIndex(where: { $0.id == end.id }) else {
            return (newest, more)
        }
        let tail = shown[(index + 1)...]
        return (newest + tail, tail.isEmpty ? more : hadOlder)
    }
    private func reloadModels() throws {
        (catalog, installed, diskBytes) = try engine.models()
    }
    func preview(_ text: String, mode: ModeId) async throws -> PreviewResult {
        try await engine.polish(text, mode: mode)
    }
    @discardableResult func perform(_ operation: (any EngineClient) throws -> Void) -> Bool {
        do {
            try operation(engine)
            reload()
            return true
        } catch {
            self.error = error.userMessage
            return false
        }
    }
    func update(_ edit: (inout Settings) -> Void) {
        var value = settings
        edit(&value)
        perform { try $0.updateSettings(value) }
    }
    /// The recommended model needs no choice of its own: without one the engine uses it.
    func useLanguageModel(_ model: ModelSpec) {
        update { settings in
            // Deleting a provider also resets every mode using it to rules, so only its choice of model goes.
            settings.providers.removeAll { $0.id == "local" }
            guard !model.recommended else { return }
            settings.providers.append(ProviderConfig(id: "local", name: "Local model", kind: .localLlama(model: model.id)))
        }
    }
    /// Not in the demo, nor with a home of its own: those leave the login item and the defaults of
    /// the user's Onset alone.
    private var usesOwnAccount: Bool {
        !engine.isDemo && ProcessInfo.processInfo.environment["INFLECT_HOME"] == nil
    }
    func login(_ enabled: Bool) async {
        guard usesOwnAccount else { update { $0.launchAtLogin = enabled }; return }
        let service = SMAppService.mainApp
        do {
            if enabled { try service.register() } else { try await service.unregister() }
            if service.status == .requiresApproval { SMAppService.openSystemSettingsLoginItems() }
            update { $0.launchAtLogin = service.status == .enabled }
        } catch { self.error = error.userMessage }
    }
    func togglePause() {
        let target = !paused
        if perform({ try $0.setPaused(target) }) {
            paused = target
        } else if !target {
            paused = false
        }
    }
    func checkForUpdates() {
        do { try engine.checkForUpdates() }
        catch { self.error = error.userMessage }
    }
    func restartToUpdate() {
        do { try engine.applyUpdate() }
        catch { self.error = error.userMessage }
    }
    func cancelDownload(_ id: ModelId) {
        if perform({ try $0.cancelDownload(id) }) { progress[id] = nil }
    }
    func remember(_ id: HistoryId, heard: String, replacement: String) {
        let existing = vocabulary
        if perform({ engine in
            let result = try engine.learnCorrection(id, heard: heard, replacement: replacement)
            let original = existing.first { $0.id == result.id }
            undoCorrection = { [weak self] in
                self?.perform { engine in
                    if let original { try engine.updateWord(original) } else { try engine.deleteWord(result.id) }
                }
            }
        }) {
            present(.remembered(replacement), for: .seconds(4))
        }
    }
    func undo() {
        undoCorrection?()
        dismiss()
    }
    func dismiss() {
        dismissal?.cancel()
        hud = nil
        undoCorrection = nil
    }
    private func present(_ value: Correction, for duration: Duration? = nil) {
        dismissal?.cancel()
        hud = value
        if let duration {
            dismissal = Task { [weak self] in
                try? await Task.sleep(for: duration)
                if !Task.isCancelled { self?.dismiss() }
            }
        }
    }
    // The downloader can report completion before the model manifest has been committed.
    private func finishDownload(_ id: ModelId) async {
        do {
            for _ in 0..<30 {
                guard progress[id]?.phase == .completed else { return }
                try reloadModels()
                if installed.contains(where: { $0.spec.id == id }) {
                    progress[id] = nil
                    return
                }
                try await Task.sleep(for: .milliseconds(100))
            }
            throw EngineFailure(message: "The download finished but the model was not registered.")
        } catch {
            progress[id]?.phase = .failed(message: error.userMessage)
        }
    }
    private func receive(_ event: EngineEvent) {
        switch event {
        case let .statusChanged(new):
            status = new
            if case .recording = new {
                level = 0
                dismiss()
            }
        case let .audioLevel(sample):
            if case .recording = status { level = sample.rms }
        case .partialText: break
        case let .dictationFinished(entry):
            lastEntry = entry
            reload()
        case .dictationSaved: reload()
        case let .downloadProgress(value):
            switch value.phase {
            case .completed:
                progress[value.modelId] = value
                Task { await finishDownload(value.modelId) }
            case .failed(message: "cancelled"): progress[value.modelId] = nil
            default: progress[value.modelId] = value
            }
        case let .correction(id, heard, replacement):
            present(.correction(id, heard: heard, replacement: replacement), for: .seconds(12))
        case let .updateStateChanged(next):
            updateState = next
        case .error, .styleChosen: break
        }
    }
}

extension EngineStatus {
    var label: String {
        switch self {
        case .ready: return CoreCopy.statusReady
        case .noModel: return "No model"
        case .needsPermission: return "Needs access"
        case .recording: return CoreCopy.statusListening
        default: return "Working"
        }
    }
}
