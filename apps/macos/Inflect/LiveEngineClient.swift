import ApplicationServices
import CoreGraphics
import Foundation
import InflectCore

// The core calls these methods in order on its observer thread. Never block it on UI work.
private nonisolated final class LiveObserver: FfiEngineObserver {
    let receive: @MainActor @Sendable (EngineEvent) -> Void

    init(_ receive: @escaping @MainActor @Sendable (EngineEvent) -> Void) {
        self.receive = receive
    }

    func onStatusChanged(status: FfiEngineStatus) {
        DispatchQueue.main.async { [receive] in receive(.statusChanged(EngineStatus(status))) }
    }
    func onAudioLevel(level: FfiAudioLevel) {
        DispatchQueue.main.async { [receive] in receive(.audioLevel(level)) }
    }
    func onPartialText(text: String) {
        DispatchQueue.main.async { [receive] in receive(.partialText(text)) }
    }
    func onDictationFinished(entry: FfiHistoryEntry) {
        DispatchQueue.main.async { [receive] in receive(.dictationFinished(HistoryEntry(entry))) }
    }
    func onDictationUnsaved(entry: FfiHistoryEntry) {
        DispatchQueue.main.async { [receive] in receive(.dictationUnsaved(HistoryEntry(entry))) }
    }
    func onDictationSaved(entry: FfiHistoryEntry) {
        DispatchQueue.main.async { [receive] in receive(.dictationSaved(HistoryEntry(entry))) }
    }
    func onTalkStarted() { DispatchQueue.main.async { [receive] in receive(.talkStarted) } }
    func onTalk(words: String) { DispatchQueue.main.async { [receive] in receive(.talk(words)) } }
    func onChatStarted() { DispatchQueue.main.async { [receive] in receive(.chatStarted) } }
    func onChatEnded(answersTheRest: Bool) { DispatchQueue.main.async { [receive] in receive(.chatEnded(answersTheRest: answersTheRest)) } }
    func onEscape() { DispatchQueue.main.async { [receive] in receive(.escape) } }
    func onStyleChosen(choice: FfiStyleChoice) {
        DispatchQueue.main.async { [receive] in receive(.styleChosen(choice)) }
    }
    func onWordLearned(word: FfiLearnedWord) {
        DispatchQueue.main.async { [receive] in receive(.wordLearned(word)) }
    }
    func onDownloadProgress(progress: FfiDownloadProgress) {
        DispatchQueue.main.async { [receive] in
            receive(.downloadProgress(DownloadProgress(modelId: ModelId(progress.modelId),
                downloadedBytes: progress.downloadedBytes, totalBytes: progress.totalBytes, phase: progress.phase)))
        }
    }
    func onError(error: FfiError) {
        DispatchQueue.main.async { [receive] in
            switch error {
            case .NoModel: receive(.statusChanged(.noModel))
            case .Permission(let kind): receive(.statusChanged(.needsPermission(PermissionKind(kind))))
            default: receive(.error(error.userMessage))
            }
        }
    }
}

// Comes on the thread that waits for the answer.
private nonisolated final class AnswerParts: FfiAnswerParts {
    let part: @MainActor @Sendable (String) -> Void
    let offer: @MainActor @Sendable (FfiToolOffer) -> Void

    init(_ part: @escaping @MainActor @Sendable (String) -> Void, offer: @escaping @MainActor @Sendable (FfiToolOffer) -> Void) { (self.part, self.offer) = (part, offer) }

    func onPart(text: String) { DispatchQueue.main.async { [part] in part(text) } }
    func onOffer(offer it: FfiToolOffer) { DispatchQueue.main.async { [offer] in offer(it) } }
}

final class LiveEngineClient: EngineClient {
    let isDemo = false
    var observer: ((EngineEvent) -> Void)?
    private let handle: InflectHandle
    private var customDownloads: [ModelId: ModelSpec] = [:]

    init() throws {
        // A nil root honors INFLECT_HOME and INFLECT_MODELS_DIR, then the platform defaults.
        handle = try InflectHandle(dataDir: nil)
        handle.setObserver(observer: LiveObserver { [weak self] event in
            guard let self else { return }
            // The engine has just checked its part. This one is known here at once, while asking for
            // everything again holds up the bar as it confirms a paste.
            if case .statusChanged(.ready) = event, !AXIsProcessTrusted() {
                observer?(.statusChanged(status))
            } else {
                observer?(event)
            }
        })
    }

    @concurrent private func run<T: Sendable>(_ operation: @Sendable (InflectHandle) throws -> T) async throws -> T {
        try Task.checkCancellation()
        return try operation(handle)
    }

    func shutdown() throws {
        handle.setObserver(observer: nil)
        try handle.shutdown()
    }
    var status: EngineStatus {
        Self.status(handle.status(), pasteAtCursor: handle.settings().paste.pasteAtCursor,
                    accessibility: check(.accessibility) == .granted, inputMonitoring: check(.inputMonitoring) == .granted)
    }
    /// Rust checks the microphone and speech model. The Mac also needs
    /// permission to listen for the shortcut and, optionally, paste.
    private static func status(_ record: FfiEngineStatus, pasteAtCursor: @autoclosure () -> Bool,
                               accessibility: @autoclosure () -> Bool,
                               inputMonitoring: @autoclosure () -> Bool) -> EngineStatus {
        let status = EngineStatus(record)
        guard status == .ready, !accessibility() else { return status }
        if pasteAtCursor() { return .needsPermission(.accessibility) }
        return inputMonitoring() ? .ready : .needsPermission(.inputMonitoring)
    }
    var settings: Settings { Settings(handle.settings()) }
    func updateSettings(_ settings: Settings) throws {
        var record = handle.settings()
        settings.apply(to: &record)
        try handle.updateSettings(settings: record)
    }
    func autoHere() async throws -> StyleChoice { try await run { try $0.autoHere() } }
    func createMode(_ mode: Mode) throws { _ = try handle.createMode(mode: mode.record) }
    func updateMode(_ mode: Mode) throws { _ = try handle.updateMode(mode: mode.record) }
    func deleteMode(_ id: ModeId) throws { try handle.deleteMode(id: id.value) }
    func polish(_ text: String, mode: ModeId) async throws -> PreviewResult {
        let run = try await run { try $0.polishText(text: text, modeId: mode.value) }
        return PreviewResult(text: run.finalText, fallback: run.usedLlm ? nil : run.fallbackReason)
    }
    var vocabulary: [VocabEntry] { get throws { try handle.listVocab().map(VocabEntry.init) } }
    func createWord(_ entry: VocabEntry) throws { _ = try handle.createVocab(entry: entry.record) }
    func updateWord(_ entry: VocabEntry) throws { _ = try handle.updateVocab(entry: entry.record) }
    func deleteWord(_ id: VocabId) throws { _ = try handle.deleteVocab(id: id.value) }

    func learnCorrection(_ id: HistoryId, heard: String, replacement: String) throws -> VocabEntry {
        guard let entry = try handle.historyEntry(id: id.value).map(HistoryEntry.init),
              let edited = fixWord(text: entry.finalText, heard: heard, meant: replacement) else {
            throw EngineFailure(message: "The original phrase was not found in this dictation.")
        }
        guard let word = try handle.learnFromCorrection(historyId: id.value, editedText: edited) else {
            throw EngineFailure(message: "Choose a shorter correction or add the word in Vocabulary.")
        }
        return VocabEntry(word)
    }
    func undoLearned(_ word: LearnedWord) throws { _ = try handle.undoLearned(word: word) }
    func history(search: String, before: HistoryId?, limit: Int?) throws -> [HistoryEntry] {
        let query = FfiHistoryQuery(search: search.isEmpty ? nil : search, modeId: nil,
                                    limit: limit.map { UInt32(clamping: $0) }, offset: nil, beforeId: before?.value)
        return try handle.queryHistory(query: query).map(HistoryEntry.init)
    }
    func deleteHistory(_ id: HistoryId) throws { _ = try handle.deleteHistoryEntry(id: id.value) }
    func clearHistory() throws { try handle.clearHistory() }

    func models() throws -> (catalog: [ModelSpec], installed: [InstalledModel], diskBytes: UInt64) {
        let list = try handle.listModels()
        var catalog = list.catalog.map(ModelSpec.init)
        var ids = Set(catalog.map(\.id))
        let installed = list.installed.map { model in
            let spec = ModelSpec(model.spec)
            if ids.insert(spec.id).inserted { catalog.append(spec) }
            customDownloads[spec.id] = nil
            return InstalledModel(spec: spec, path: model.path, sizeBytes: model.sizeBytes,
                                  sha256: model.sha256, installedAt: model.installedAt)
        }
        catalog += customDownloads.values.filter { !ids.contains($0.id) }.sorted { $0.name < $1.name }
        return (catalog, installed, try handle.modelDiskUsage().totalBytes)
    }
    func download(_ model: ModelSpec) throws {
        try handle.startModelSpecDownload(spec: model.record)
        customDownloads[model.id] = model
    }
    func cancelDownload(_ id: ModelId) throws {
        _ = try handle.cancelModelDownload(id: id.value)
        customDownloads[id] = nil
    }
    func deleteModel(_ id: ModelId) throws { try handle.deleteModel(id: id.value) }
    func selectModel(_ id: ModelId) throws { try handle.selectModel(id: id.value) }
    func lookup(_ link: String) async throws -> [ModelCandidate] {
        let repo = try await run { try $0.lookupHuggingfaceModel(urlOrRef: link) }
        return repo.selected.map { [$0] } ?? repo.candidates
    }
    func searchModels(_ query: String) async throws -> [String] {
        try await run { try $0.searchHuggingfaceModels(query: query, limit: 12).filter { !$0.gated }.map(\.repo) }
    }
    func importModel(_ path: String) async throws -> ModelKind {
        let model = try await run { try $0.importLocalModel(path: path, kind: nil) }
        return ModelKind(model.spec.kind)
    }
    func inspect(_ candidate: ModelCandidate, kind: ModelKind) async throws -> ModelSpec {
        ModelSpec(try await run { try $0.describeHuggingfaceCandidate(candidate: candidate, kind: kind.record) })
    }

    func createProvider(_ provider: ProviderConfig) throws { _ = try handle.createProvider(config: provider.record) }
    func updateProvider(_ provider: ProviderConfig) throws { _ = try handle.updateProvider(config: provider.record) }
    func deleteProvider(_ id: ProviderId) throws { try handle.deleteProvider(id: id.value) }
    func testConnection(_ id: ProviderId) async throws -> ConnectionVerdict {
        try await run { try $0.testProvider(id: id.value) }
    }
    func chatgptStatus() async throws -> ChatGptStatus { try await run { try $0.chatgptStatus() } }
    func startChatgptSignIn(anotherAccount: Bool) async throws -> String {
        try await run { try $0.startChatgptSignIn(anotherAccount: anotherAccount) }
    }
    func cancelChatgptSignIn() async throws { try await run { try $0.cancelChatgptSignIn() } }
    func disconnectChatgpt() async throws -> Bool { try await run { try $0.disconnectChatgpt() } }
    func saveAPIKey(_ key: String, for ref: SecretRef) throws {
        try handle.setProviderApiKey(keyRef: ref.value, secret: key)
    }
    func connectSearch(key: String) throws { try handle.connectSearch(key: key) }
    func disconnectSearch() throws { try handle.disconnectSearch() }
    func testSearch() async throws -> ConnectionVerdict { try await run { try $0.testSearch() } }
    var tools: [FfiToolServer] { get throws { try handle.tools() } }
    func lookAtTool(_ new: FfiNewTool) async throws -> FfiToolLook { try await run { try $0.lookAtTool(new: new) } }
    func addTool(_ new: FfiNewTool, allowed: [String]) throws -> String { try handle.addTool(new: new, allowed: allowed) }
    func changeTool(_ id: String, isOn: Bool, allowed: [String]) throws { try handle.changeTool(id: id, isOn: isOn, allowed: allowed) }
    func removeTool(_ id: String) throws { try handle.removeTool(id: id) }
    func testTool(_ id: String) async throws -> FfiToolLook { try await run { try $0.testTool(id: id) } }
    func check(_ permission: PermissionKind) -> PermissionState { handle.checkPermission(kind: permission.record) }
    func request(_ permission: PermissionKind) async throws -> PermissionState {
        let kind = permission.record
        return try await run { try $0.requestPermission(kind: kind) }
    }
    func openSettings(_ kind: PermissionKind) throws { try handle.openPermissionSettings(kind: kind.record) }
    var microphones: [AudioDevice] { get throws { try handle.listMicrophones() } }
    func setPaused(_ paused: Bool) throws {
        if paused { try handle.stop() } else { try handle.start() }
    }
    func armHotkey() async throws { try await run { try $0.start() } }
    func disarmHotkey() async throws { try await run { try $0.stop() } }
    func stopIfNothingWaits() async throws -> Bool { try await run { try $0.stopIfNothingWaits() } }
    func ensureHotkeyActive() async throws { try await run { try $0.ensureHotkeyActive() } }
    func appInFront(_ bundleId: String?, name: String) { handle.appInFront(bundleId: bundleId, name: name) }
    func ownField(_ beforeCursor: String?) { handle.ownField(beforeCursor: beforeCursor) }
    func chatGoesOn() { handle.chatGoesOn() }
    func fetchStatus() async -> EngineStatus {
        guard let (record, pasteAtCursor) = try? await run({ ($0.status(), $0.settings().paste.pasteAtCursor) }) else {
            return .noModel
        }
        return Self.status(record, pasteAtCursor: pasteAtCursor, accessibility: AXIsProcessTrusted(),
                           inputMonitoring: CGPreflightListenEventAccess())
    }
    func readAccess() async throws -> Access {
        let (read, pasteAtCursor, microphones) = try await run { handle in
            (handle.access(), handle.settings().paste.pasteAtCursor, Result { try handle.listMicrophones() })
        }
        guard let read else { throw EngineFailure(message: "The engine has stopped.") }
        var access = Access(
            permissions: [.microphone: read.microphone, .accessibility: read.accessibility, .inputMonitoring: read.inputMonitoring],
            status: Self.status(read.status, pasteAtCursor: pasteAtCursor, accessibility: read.accessibility == .granted,
                                inputMonitoring: read.inputMonitoring == .granted))
        do { access.microphones = try microphones.get() } catch { access.problem = error.userMessage }
        return access
    }
    func beginDictation(_ trigger: RecordingTrigger) throws { try handle.beginDictation(trigger: trigger) }
    func endDictation() throws { try handle.endDictation() }
    func cancelDictation() throws { try handle.cancelDictation() }
    var helperServers: [HelperServer] { handle.settings().helper.servers }
    func saveHelperServers(_ servers: [HelperServer]) { keep { $0.servers = servers } }
    var helperTold: [HelperTold] { handle.settings().helper.told }
    func saveHelperTold(_ told: [HelperTold]) { keep { $0.told = told } }
    var helperTimers: [HelperTimer] { handle.settings().helper.timers }
    func saveHelperTimers(_ timers: [HelperTimer]) { keep { $0.timers = timers } }
    private func keep(_ edit: (inout FfiHelperSettings) -> Void) {
        var record = handle.settings()
        edit(&record.helper)
        do { try handle.updateSettings(settings: record) } catch { observer?(.error(error.userMessage)) }
    }
    func answer(_ question: FfiThreadQuestion, desk: FfiHelperDesk, offer: @escaping @MainActor @Sendable (FfiToolOffer) -> Void, part: @escaping @MainActor @Sendable (String) -> Void) async -> FfiTalkDone {
        (try? await run { $0.answer(id: question.id, system: question.system, user: question.user, search: question.search, window: question.window, desk: desk, parts: AnswerParts(part, offer: offer)) }) ?? .notAnswered(id: question.id, why: .failed)
    }
    func allowTool(_ number: UInt64) { handle.allowTool(number: number) }
    func look(_ id: UInt64, of: FfiLook, desk: FfiHelperDesk) async -> FfiTalkDone {
        // As the user set it for this Mac, not as the place has it.
        let fahrenheit = UnitTemperature(forLocale: .current) == .fahrenheit
        return (try? await run { $0.look(id: id, of: of, fahrenheit: fahrenheit, desk: desk) }) ?? .looked(id: id, found: .failed(.failed))
    }
    func picture(_ id: UInt64, image: String, desk: FfiHelperDesk) async -> Data? { try? await run { $0.picture(id: id, image: image, desk: desk) } }
    func selection() async -> FfiSelected { (try? await run { $0.selection() }) ?? .nothing }
    func replaceSelection(place: String, old: String, text: String) async -> FfiReplaced {
        (try? await run { $0.replaceSelection(place: place, old: old, text: text) }) ?? .failed
    }
    func saveWeatherPlace(_ place: String?) { keep { $0.weatherPlace = place } }
    func turn(_ setting: String, on: Bool) {
        do { try handle.setSetting(id: setting, value: .bool(value: on)) } catch { observer?(.error(error.userMessage)) }
    }
    func diagnostics() -> FfiDiagnosticsSnapshot { handle.diagnostics() }
    func diagnosticsJSON() throws -> String { try handle.diagnosticsJson() }
    func logHotkeyArmState(_ state: HotkeyArmState, reason: String?) {
        handle.logHotkeyArmState(state: state, reason: reason)
    }
    func logBuddy(_ reason: String) { handle.logBuddy(reason: reason) }

    func logUpdate(_ step: FfiUpdateStep, version: String?, reason: String?) {
        handle.logUpdate(step: step, version: version, reason: reason)
    }
}
