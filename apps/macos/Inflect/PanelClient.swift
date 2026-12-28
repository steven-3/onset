import Foundation
import InflectCore

nonisolated enum EngineOperation: Codable {
    case showMenu, quit, showHint, menuFrame(CGRect?)
    /// What the resident process knows and no engine call returns.
    case session
    case windowOpen(Bool)
    /// The window process is about to start over in place, and has.
    case restarting, ready
    case status
    case settings
    case updateSettings(Settings)
    case autoHere
    case createMode(Mode)
    case updateMode(Mode)
    case deleteMode(ModeId)
    case vocabulary
    case createWord(VocabEntry)
    case updateWord(VocabEntry)
    case deleteWord(VocabId)
    case learnCorrection(HistoryId, String, String)
    case undoLearned(LearnedWord)
    case history(String, HistoryId?, Int?)
    case deleteHistory(HistoryId)
    case clearHistory
    case models
    case download(ModelSpec)
    case cancelDownload(ModelId)
    case deleteModel(ModelId)
    case lookup(String)
    case inspect(ModelCandidate, ModelKind)
    case searchModels(String)
    case importModel(String)
    case selectModel(ModelId)
    case createProvider(ProviderConfig)
    case updateProvider(ProviderConfig)
    case deleteProvider(ProviderId)
    case testConnection(ProviderId)
    case saveAPIKey(String, SecretRef)
    case connectSearch(String), disconnectSearch, testSearch
    case tools, lookAtTool(FfiNewTool), addTool(FfiNewTool, [String]), changeTool(String, Bool, [String]), removeTool(String), testTool(String)
    case chatgptStatus, startChatgptSignIn(Bool), cancelChatgptSignIn, disconnectChatgpt
    case polish(String, ModeId)
    case check(PermissionKind)
    case request(PermissionKind)
    case openSettings(PermissionKind)
    case refreshAccess(Int)
    case microphones
    case setPaused(Bool)
    case setShortcutSuspended(Bool)
    case beginDictation(RecordingTrigger)
    case endDictation
    case cancelDictation
    case buildInfo
    case updateState
    case checkForUpdates
    case applyUpdate
    case helper, askHelper(HelperRequest)

    @MainActor func execute(on engine: any EngineClient) async throws -> Data {
        let encoder = JSONEncoder()
        switch self {
        case .showMenu, .quit, .showHint, .menuFrame, .session, .windowOpen, .restarting, .ready, .refreshAccess: break
        case .status: return try encoder.encode(engine.status)
        case .settings: return try encoder.encode(engine.settings)
        case let .updateSettings(settings): try engine.updateSettings(settings)
        case .autoHere: return try encoder.encode(try await engine.autoHere())
        case let .createMode(mode): try engine.createMode(mode)
        case let .updateMode(mode): try engine.updateMode(mode)
        case let .deleteMode(id): try engine.deleteMode(id)
        case .vocabulary: return try encoder.encode(try engine.vocabulary)
        case let .createWord(entry): try engine.createWord(entry)
        case let .updateWord(entry): try engine.updateWord(entry)
        case let .deleteWord(id): try engine.deleteWord(id)
        case let .learnCorrection(id, heard, replacement): return try encoder.encode(try engine.learnCorrection(id, heard: heard, replacement: replacement))
        case let .undoLearned(word): try engine.undoLearned(word)
        case let .history(search, before, limit):
            return try encoder.encode(try engine.history(search: search, before: before, limit: limit))
        case let .deleteHistory(id): try engine.deleteHistory(id)
        case .clearHistory: try engine.clearHistory()
        case .models:
            let list = try engine.models()
            return try encoder.encode(ModelInventory(catalog: list.catalog, installed: list.installed, diskBytes: list.diskBytes))
        case let .download(model): try engine.download(model)
        case let .cancelDownload(id): try engine.cancelDownload(id)
        case let .deleteModel(id): try engine.deleteModel(id)
        case let .lookup(link): return try encoder.encode(try await engine.lookup(link))
        case let .inspect(candidate, kind): return try encoder.encode(try await engine.inspect(candidate, kind: kind))
        case let .searchModels(query): return try encoder.encode(try await engine.searchModels(query))
        case let .importModel(path): return try encoder.encode(try await engine.importModel(path))
        case let .selectModel(id): try engine.selectModel(id)
        case let .createProvider(provider): try engine.createProvider(provider)
        case let .updateProvider(provider): try engine.updateProvider(provider)
        case let .deleteProvider(id): try engine.deleteProvider(id)
        case let .testConnection(id): return try encoder.encode(try await engine.testConnection(id))
        case let .saveAPIKey(key, ref): try engine.saveAPIKey(key, for: ref)
        case let .connectSearch(key): try engine.connectSearch(key: key)
        case .disconnectSearch: try engine.disconnectSearch()
        case .testSearch: return try encoder.encode(try await engine.testSearch())
        case .tools: return try encoder.encode(try engine.tools)
        case let .lookAtTool(new): return try encoder.encode(try await engine.lookAtTool(new))
        case let .addTool(new, allowed): return try encoder.encode(try engine.addTool(new, allowed: allowed))
        case let .changeTool(id, isOn, allowed): try engine.changeTool(id, isOn: isOn, allowed: allowed)
        case let .removeTool(id): try engine.removeTool(id)
        case let .testTool(id): return try encoder.encode(try await engine.testTool(id))
        case .chatgptStatus: return try encoder.encode(try await engine.chatgptStatus())
        case let .startChatgptSignIn(another): return try encoder.encode(try await engine.startChatgptSignIn(anotherAccount: another))
        case .cancelChatgptSignIn: try await engine.cancelChatgptSignIn()
        case .disconnectChatgpt: return try encoder.encode(try await engine.disconnectChatgpt())
        case let .polish(text, mode): return try encoder.encode(try await engine.polish(text, mode: mode))
        case let .check(permission): return try encoder.encode(engine.check(permission))
        case let .request(permission): return try encoder.encode(try await engine.request(permission))
        case let .openSettings(kind): try engine.openSettings(kind)
        case .microphones: return try encoder.encode(try engine.microphones)
        case let .setShortcutSuspended(value): try engine.setShortcutSuspended(value)
        case let .setPaused(paused): try engine.setPaused(paused)
        case .beginDictation(let trigger): try engine.beginDictation(trigger)
        case .endDictation: try engine.endDictation()
        case .cancelDictation: try engine.cancelDictation()
        case .buildInfo: return try encoder.encode(engine.buildInfo)
        case .updateState: return try encoder.encode(engine.updateState)
        case .checkForUpdates: try engine.checkForUpdates()
        case .applyUpdate: try engine.applyUpdate()
        case .helper: return try encoder.encode(engine.helper)
        case let .askHelper(request): try engine.askHelper(request)
        }
        return try encoder.encode(true)
    }
}

final class PanelClient: EngineClient {
    let isDemo: Bool
    let connection = PanelConnection()
    var observer: ((EngineEvent) -> Void)?

    init(demo: Bool) { isDemo = demo }

    func shutdown() {}
    var status: EngineStatus { (try? connection.call(.status)) ?? .noModel }
    var settings: Settings { (try? connection.call(.settings)) ?? Settings() }
    func updateSettings(_ settings: Settings) throws { try connection.perform(.updateSettings(settings)) }
    func autoHere() async throws -> StyleChoice { try await connection.run(.autoHere) }
    func createMode(_ mode: Mode) throws { try connection.perform(.createMode(mode)) }
    func updateMode(_ mode: Mode) throws { try connection.perform(.updateMode(mode)) }
    func deleteMode(_ id: ModeId) throws { try connection.perform(.deleteMode(id)) }
    var vocabulary: [VocabEntry] { get throws { try connection.call(.vocabulary) } }
    func createWord(_ entry: VocabEntry) throws { try connection.perform(.createWord(entry)) }
    func updateWord(_ entry: VocabEntry) throws { try connection.perform(.updateWord(entry)) }
    func deleteWord(_ id: VocabId) throws { try connection.perform(.deleteWord(id)) }
    func learnCorrection(_ id: HistoryId, heard: String, replacement: String) throws -> VocabEntry { try connection.call(.learnCorrection(id, heard, replacement)) }
    func undoLearned(_ word: LearnedWord) throws { try connection.perform(.undoLearned(word)) }
    func history(search: String, before: HistoryId?, limit: Int?) throws -> [HistoryEntry] {
        try connection.call(.history(search, before, limit))
    }
    func deleteHistory(_ id: HistoryId) throws { try connection.perform(.deleteHistory(id)) }
    func clearHistory() throws { try connection.perform(.clearHistory) }
    func models() throws -> (catalog: [ModelSpec], installed: [InstalledModel], diskBytes: UInt64) {
        let list: ModelInventory = try connection.call(.models)
        return (list.catalog, list.installed, list.diskBytes)
    }
    func download(_ model: ModelSpec) throws { try connection.perform(.download(model)) }
    func cancelDownload(_ id: ModelId) throws { try connection.perform(.cancelDownload(id)) }
    func deleteModel(_ id: ModelId) throws { try connection.perform(.deleteModel(id)) }
    func lookup(_ link: String) async throws -> [ModelCandidate] { try await connection.run(.lookup(link)) }
    func inspect(_ candidate: ModelCandidate, kind: ModelKind) async throws -> ModelSpec { try await connection.run(.inspect(candidate, kind)) }
    func searchModels(_ query: String) async throws -> [String] { try await connection.run(.searchModels(query)) }
    func importModel(_ path: String) async throws -> ModelKind { try await connection.run(.importModel(path)) }
    func selectModel(_ id: ModelId) throws { try connection.perform(.selectModel(id)) }
    func createProvider(_ provider: ProviderConfig) throws { try connection.perform(.createProvider(provider)) }
    func updateProvider(_ provider: ProviderConfig) throws { try connection.perform(.updateProvider(provider)) }
    func deleteProvider(_ id: ProviderId) throws { try connection.perform(.deleteProvider(id)) }
    func testConnection(_ id: ProviderId) async throws -> ConnectionVerdict { try await connection.run(.testConnection(id)) }
    func saveAPIKey(_ key: String, for ref: SecretRef) throws { try connection.perform(.saveAPIKey(key, ref)) }
    func connectSearch(key: String) throws { try connection.perform(.connectSearch(key)) }
    func disconnectSearch() throws { try connection.perform(.disconnectSearch) }
    func testSearch() async throws -> ConnectionVerdict { try await connection.run(.testSearch) }
    var tools: [FfiToolServer] { get throws { try connection.call(.tools) } }
    func lookAtTool(_ new: FfiNewTool) async throws -> FfiToolLook { try await connection.run(.lookAtTool(new)) }
    func addTool(_ new: FfiNewTool, allowed: [String]) throws -> String { try connection.call(.addTool(new, allowed)) }
    func changeTool(_ id: String, isOn: Bool, allowed: [String]) throws { try connection.perform(.changeTool(id, isOn, allowed)) }
    func removeTool(_ id: String) throws { try connection.perform(.removeTool(id)) }
    func testTool(_ id: String) async throws -> FfiToolLook { try await connection.run(.testTool(id)) }
    func chatgptStatus() async throws -> ChatGptStatus { try await connection.run(.chatgptStatus) }
    func startChatgptSignIn(anotherAccount: Bool) async throws -> String { try await connection.run(.startChatgptSignIn(anotherAccount)) }
    func cancelChatgptSignIn() async throws { let _: Bool = try await connection.run(.cancelChatgptSignIn) }
    func disconnectChatgpt() async throws -> Bool { try await connection.run(.disconnectChatgpt) }
    func polish(_ text: String, mode: ModeId) async throws -> PreviewResult { try await connection.run(.polish(text, mode)) }
    func check(_ permission: PermissionKind) -> PermissionState { (try? connection.call(.check(permission))) ?? .denied }
    func request(_ permission: PermissionKind) async throws -> PermissionState { try await connection.run(.request(permission)) }
    func openSettings(_ kind: PermissionKind) throws { try connection.perform(.openSettings(kind)) }
    func refreshAccess(_ number: Int) { connection.post(.refreshAccess(number)) }
    var microphones: [AudioDevice] { get throws { try connection.call(.microphones) } }
    func setShortcutSuspended(_ value: Bool) throws { try connection.perform(.setShortcutSuspended(value)) }
    func setPaused(_ paused: Bool) throws { try connection.perform(.setPaused(paused)) }
    func beginDictation(_ trigger: RecordingTrigger) throws { try connection.perform(.beginDictation(trigger)) }
    func endDictation() throws { try connection.perform(.endDictation) }
    func cancelDictation() throws { try connection.perform(.cancelDictation) }
    var buildInfo: BuildInfo { (try? connection.call(.buildInfo)) ?? BuildInfo(InflectCore.buildInfo()) }
    var updateState: UpdateState { (try? connection.call(.updateState)) ?? .idle }
    func checkForUpdates() throws { try connection.perform(.checkForUpdates) }
    func applyUpdate() throws { try connection.perform(.applyUpdate) }
    var helper: HelperState { (try? connection.call(.helper)) ?? HelperState() }
    func askHelper(_ request: HelperRequest) throws { try connection.perform(.askHelper(request)) }
}
