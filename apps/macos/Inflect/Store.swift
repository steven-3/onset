import AppKit
import InflectCore
import Observation
import ServiceManagement

@Observable final class Store {
    var section = SectionName.history
    var tab = SettingsTab.general
    /// The group of Models to show, set by whoever opens the page and cleared by it.
    var modelKind: ModelKind?
    var sidebar = true
    /// Set by the menu and cleared by the view that acts on it.
    var findInHistory = false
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
    /// The servers with tools that Buddy may use.
    private(set) var tools: [FfiToolServer] = []
    /// Nil until it was asked for.
    var chatgpt: ChatGptStatus?
    private(set) var microphones: [AudioDevice] = []
    @ObservationIgnored private var recorderWatch: [NSObjectProtocol] = []
    private(set) var status: EngineStatus
    private(set) var paused = false
    private(set) var permissions: [PermissionKind: PermissionState] = [:]
    /// The number of the newest refresh. The answer to an older one comes too late to count.
    @ObservationIgnored private var refresh = 0
    private(set) var progress: [ModelId: DownloadProgress] = [:]
    private(set) var lastEntry: HistoryEntry?
    let buildInfo: BuildInfo
    private(set) var updateState: UpdateState { didSet { if updateState != oldValue { onUpdateStateChange?() } } }
    @ObservationIgnored var onUpdateStateChange: (() -> Void)?
    private(set) var helper: HelperState
    private var languageModelOfferDismissed = false
    private static let offerDismissedKey = "DismissedLanguageModelOffer"
    func showHint() {
        do { try (engine as? PanelClient)?.connection.perform(.showHint) }
        catch { self.error = error.userMessage }
    }
    private(set) var level: Float = 0
    /// What Auto does, or would do, in the app that was in front when the popover opened.
    var autoHere: StyleChoice?
    var error: String?
    /// The word just added with "Fix a word" in History.
    var remembered: String? { didSet { if remembered != oldValue { onIndicatorChange?() } } }
    @ObservationIgnored var onIndicatorChange: (() -> Void)?
    @ObservationIgnored private var dismissal: Task<Void, Never>?
    @ObservationIgnored private var undoCorrection: (() -> Void)?

    /// With a `session` nothing here waits for macOS to tell a permission: the first frame shows what
    /// the resident process knew, and the caller refreshes after it. Should it not know yet, no
    /// warning shows until there is one.
    init(_ engine: any EngineClient, session: PanelSession? = nil) {
        paused = session?.paused ?? false
        self.engine = engine
        settings = engine.settings
        status = session.map { $0.status ?? .ready } ?? engine.status
        permissions = session?.permissions ?? [:]
        buildInfo = engine.buildInfo
        updateState = engine.updateState
        helper = engine.helper
        languageModelOfferDismissed = usesOwnAccount && UserDefaults.standard.bool(forKey: Self.offerDismissedKey)
        engine.observer = { [weak self] event in self?.receive(event) }
        do { microphones = try engine.microphones } catch { self.error = error.userMessage }
        if session == nil { refreshPermissions() }
        load()
    }

    /// Without a choice the engine takes the recommended one.
    var activeModel: ModelSpec? {
        installed.first {
            settings.speechModel.map { [spec = $0.spec] in $0 == spec.id } ?? ($0.spec.kind == .speech && $0.spec.recommended)
        }?.spec
    }
    /// What the installed language models can do, as the engine picks among them.
    var languageModels: FfiLanguageModels {
        var chosen: String?
        if case let .localLlama(id) = settings.providers.first(where: { $0.id == "local" })?.kind { chosen = id.value }
        return InflectCore.languageModels(installed: installed.map(\.record), chosen: chosen)
    }
    /// The language model in use.
    var languageModel: ModelSpec? {
        let id = languageModels.inUse
        return installed.first { $0.spec.id.value == id }?.spec
    }
    /// The language model to download when none follows the instructions of a mode.
    var missingLanguageModel: ModelSpec? {
        languageModels.needed == nil ? nil : catalog.first { $0.kind == .llm && $0.recommended }
    }
    /// The model to offer where the user did not ask for one: none does what the picked mode, or
    /// Auto in some app, needs.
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
    /// Reads the settings again too: a sign-in adds the service, and disconnecting takes it out.
    func readChatgpt() async {
        do {
            let status = try await engine.chatgptStatus()
            if chatgpt != nil && chatgpt?.state != status.state { reload() }
            chatgpt = status
        } catch { self.error = error.userMessage }
    }
    func dismissLanguageModelOffer() {
        languageModelOfferDismissed = true
        if usesOwnAccount { UserDefaults.standard.set(true, forKey: Self.offerDismissedKey) }
    }
    var currentMic: String {
        // The engine takes no other one in its place, so none is named here.
        if let chosen = settings.micDevice { return microphones.first { $0.id == chosen }?.name ?? CoreCopy.micNotConnected }
        return microphones.first { $0.isDefault }?.name ?? "System Default"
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
    func modeName(_ id: ModeId) -> String { settings.modeName(id) }
    var requiredPermissions: [PermissionKind] {
        if settings.paste.pasteAtCursor || permissions[.accessibility] == .granted { return [.microphone, .accessibility] }
        return [.microphone, .inputMonitoring]
    }
    /// Asks macOS again and returns at once. What is shown stays until the answer comes.
    func refreshPermissions() {
        refresh += 1
        engine.refreshAccess(refresh)
        guard usesOwnAccount else { return }
        Task { [refresh] in
            let opens = await Self.opensAtLogin()
            if refresh == self.refresh { settings.launchAtLogin = opens }
        }
    }
    @concurrent private nonisolated static func opensAtLogin() async -> Bool { SMAppService.mainApp.status == .enabled }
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
            let asks = kind == .microphone && permissions[kind] != .denied
            if asks || kind != .microphone { permissions[kind] = try await engine.request(kind) }
            // Somebody who has just said no to macOS is told where to change it, and not sent there.
            if permissions[kind] != .granted && !asks { try engine.openSettings(kind) }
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
        load()
    }
    private func load() {
        do {
            vocabulary = try engine.vocabulary
            try loadHistory()
            try reloadModels()
            tools = try engine.tools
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
    /// Removes the dictation from the lists too, the pages already shown included.
    func deleteHistory(_ id: HistoryId) {
        guard perform({ try $0.deleteHistory(id) }) else { return }
        history.removeAll { $0.id == id }
        searchResults.removeAll { $0.id == id }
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
    @discardableResult func update(_ edit: (inout Settings) -> Void) -> Bool {
        var value = settings
        edit(&value)
        return perform { try $0.updateSettings(value) }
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
            refreshPermissions()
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
        do {
            try engine.checkForUpdates()
            // Not the answer to an earlier check until the event comes.
            updateState = engine.updateState
        }
        catch { self.error = error.userMessage }
    }
    func restartToUpdate() {
        do { try engine.applyUpdate() }
        catch { self.error = error.userMessage }
    }
    /// The answer comes as a change of `helper`.
    func askHelper(_ request: HelperRequest) {
        do { try engine.askHelper(request) } catch { self.error = error.userMessage }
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
            present(replacement)
        }
    }
    func undo() {
        undoCorrection?()
        dismiss()
    }
    func dismiss() {
        dismissal?.cancel()
        remembered = nil
        undoCorrection = nil
    }
    private func present(_ term: String) {
        dismissal?.cancel()
        remembered = term
        dismissal = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(DesignTokens.DurationMs.notice))
            if !Task.isCancelled { self?.dismiss() }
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
        case let .accessRead(number, access):
            guard number == refresh else { return }
            permissions = access.permissions
            status = access.status
            if let microphones = access.microphones { self.microphones = microphones }
            if let problem = access.problem { error = problem }
        case let .audioLevel(sample):
            if case .recording = status { level = sample.rms }
        case .partialText: break
        case let .dictationFinished(entry):
            lastEntry = entry
            reload()
        case .dictationSaved, .wordLearned, .learnedWordUndone: reload()
        // The recording bar has the words. History does not.
        case .dictationUnsaved: break
        case let .downloadProgress(value):
            switch value.phase {
            case .completed:
                progress[value.modelId] = value
                Task { await finishDownload(value.modelId) }
            case .failed(message: "cancelled"): progress[value.modelId] = nil
            default: progress[value.modelId] = value
            }
        case let .updateStateChanged(next):
            updateState = next
        case let .helperChanged(next):
            helper = next
            // A card can turn off its kind.
            if let choice = next.choice, choice != settings.helper { settings.helper = choice }
        case .error, .styleChosen, .talkStarted, .talk, .chatStarted, .chatEnded, .escape: break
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
