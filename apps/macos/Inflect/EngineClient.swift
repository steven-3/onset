import Foundation
import InflectCore

nonisolated let CoreCopy: FfiSharedCopy = sharedCopy()

nonisolated struct Identifier<Tag>: Hashable, ExpressibleByStringLiteral, Codable {
    let value: String
    init(_ value: String = UUID().uuidString) { self.value = value }
    init(stringLiteral value: String) { self.value = value }
}

typealias ModeId = Identifier<Mode>
typealias VocabId = Identifier<VocabEntry>
typealias ModelId = Identifier<ModelSpec>
typealias ProviderId = Identifier<ProviderConfig>
typealias HistoryId = Identifier<HistoryEntry>
typealias SecretRef = Identifier<ProviderKind>

typealias ModeKind = FfiModeKind
typealias Style = FfiStyle
typealias StyleRule = FfiStyleRule
typealias AppStyles = FfiAppStyles
typealias AppliedStyle = FfiAppliedStyle
typealias StyleChoice = FfiStyleChoice
typealias LearnedWord = FfiLearnedWord
typealias UpdateChannel = FfiUpdateChannel
typealias BuildChannel = FfiBuildChannel
typealias UpdateSettings = FfiUpdateSettings

nonisolated enum PolishBackend: Hashable, Codable {
    case rules, llm(ProviderId)
}

nonisolated struct Mode: Identifiable, Equatable, Codable {
    var id = ModeId()
    var name: String
    var kind: ModeKind
    var polish: PolishBackend = .rules
}

nonisolated enum VocabSource: String, Codable { case manual = "Manual", learned = "Learned" }

nonisolated struct VocabEntry: Identifiable, Codable {
    var id = VocabId()
    var term: String
    var heardAs: [String]
    var source: VocabSource = .manual
    var enabled = true
    var hits: UInt32 = 0
}

nonisolated enum ModelKind: String, Codable {
    case speech = "Speech", llm = "Rewriting", speaker = "Voices"
    /// The kinds the user chooses a model of.
    static let choices: [ModelKind] = [.speech, .llm]

    init(_ kind: FfiModelKind) {
        self = switch kind {
        case .speech: .speech
        case .llm: .llm
        case .speaker: .speaker
        }
    }
    var record: FfiModelKind {
        switch self {
        case .speech: .speech
        case .llm: .llm
        case .speaker: .speaker
        }
    }
}

typealias ModelSource = FfiModelSource
typealias ModelCandidate = FfiHuggingFaceCandidate
typealias ConnectionVerdict = FfiConnectionVerdict
typealias ModelBenchmarks = FfiModelBenchmarks

nonisolated struct ModelSpec: Identifiable, Codable {
    var id: ModelId
    var kind: ModelKind
    var name: String
    var source: ModelSource
    var sha256: String?
    var sizeBytes: UInt64
    var license: String
    var languages: [String]
    var description: String?
    var recommended = false
    var benchmarks: ModelBenchmarks?
    var capabilities = FfiModelCapabilities(vocabularyHints: false, wordTimings: false, streaming: false)
}

nonisolated struct InstalledModel: Codable {
    var spec: ModelSpec
    var path: String
    var sizeBytes: UInt64
    var sha256: String?
    var installedAt: UInt64
}

typealias DownloadPhase = FfiDownloadPhase

nonisolated struct DownloadProgress: Codable {
    var modelId: ModelId
    var downloadedBytes: UInt64
    var totalBytes: UInt64?
    var phase: DownloadPhase
}

nonisolated enum ProviderKind: Equatable, Codable {
    case localLlama(model: ModelId)
    case openAiCompatible(baseUrl: String, model: String, key: SecretRef?)
    case anthropic(model: String, key: SecretRef)
    case gemini(model: String, key: SecretRef)
}

nonisolated struct ProviderConfig: Identifiable, Equatable, Codable {
    var id: ProviderId
    var name: String
    var kind: ProviderKind
}

typealias HotkeyBinding = FfiHotkeyBinding
typealias Activation = FfiActivation

nonisolated struct PasteBehavior: Codable {
    var pasteAtCursor = true
    var restoreClipboard = true
}

nonisolated struct WarmPolicy: Codable {
    var unloadAfterIdleSecs: UInt32? = automaticIdleSecs()
    var prerollMs: UInt32 = 0
}

nonisolated struct HistoryPolicy: Codable {
    var enabled = true
    var maxEntries: UInt32?
    var retentionDays: UInt32?
}

nonisolated struct Settings: Codable {
    var hotkey = HotkeyBinding(modifiers: [.rightOption], key: nil)
    var activation = Activation.holdAndDoubleTap
    var micDevice: String?
    var speechModel: ModelId?
    /// A language code, or "any". Nil is this Mac's first language.
    var spokenLanguage: String?
    /// Read and changed with `picked`, `pick` and `otherApps`.
    var mode: ModeId = "clean"
    var modeForOtherApps: ModeId?
    var modes: [Mode] = []
    var providers: [ProviderConfig] = []
    var paste = PasteBehavior()
    var warm = WarmPolicy()
    var history = HistoryPolicy()
    var sounds = true
    var launchAtLogin = false
    var learnFromEdits = true
    var smartFormatting = false
    var readScreen = true
    /// The bar's words keep up while the user talks, instead of arriving at pauses.
    var liveWords = true
    /// What others in the room and a television say is left out.
    var ownVoice = false
    /// Auto and its rules. The engine supplies both.
    var appStyles = defaultAppStyles()
    /// Update channel and background check policy.
    var updates = defaultUpdateSettings()
}

nonisolated struct AppContext: Codable {
    var bundleId: String?
    var appName: String
    var windowTitle: String?
    var isSecureField = false
}

nonisolated struct Timings: Codable {
    var keyDownToFirstSampleMs: UInt32?
    var sttMs: UInt32?
    var polishMs: UInt32?
    var deliverMs: UInt32?
    var releaseToInsertMs: UInt32?
}

nonisolated struct HistoryEntry: Identifiable, Codable {
    var id = HistoryId()
    var createdAt: UInt64
    var rawText: String
    var finalText: String
    var mode: ModeId
    var model: ModelId
    var app: AppContext?
    var audioMs: UInt32
    var timings = Timings()
    var status = HistoryStatus.delivered
    /// A password field was focused at some point of the dictation.
    var sensitive = false
    /// The app that kept typing private when the words were not pasted.
    var blockedBy: String?
    /// The style an app rule chose. `mode` is then that style's mode.
    var style: AppliedStyle?
    /// How the language model's rewrite went, in a few words. Absent in a mode that asks for none.
    var rewrite: String?
}

nonisolated enum HistoryStatus: Equatable, Codable {
    case delivered, notPasted(NotPastedReason), cancelled

    /// Plain words for a dictation whose text never reached the app.
    var label: String? {
        switch self {
        case .delivered: nil
        case .notPasted: CoreCopy.historyStatusNotPasted
        case .cancelled: CoreCopy.historyStatusCancelled
        }
    }
}

nonisolated enum NotPastedReason: String, Codable {
    case deliveryFailed, secureField

    var record: FfiNotPastedReason {
        switch self {
        case .deliveryFailed: .deliveryFailed
        case .secureField: .secureField
        }
    }
}

nonisolated enum PermissionKind: String, CaseIterable, Codable {
    case microphone = "Microphone", accessibility = "Accessibility", inputMonitoring = "Input Monitoring"
}

typealias DiagnosticsProcess = FfiDiagnosticsProcess
typealias PermissionState = FfiPermissionState
typealias RecordingTrigger = FfiRecordingTrigger
typealias AudioDevice = FfiAudioDevice
typealias AudioLevel = FfiAudioLevel
typealias HotkeyTapKind = FfiHotkeyTapKind
typealias HotkeyArmState = FfiHotkeyArmState
typealias DictationOutcome = FfiDictationOutcome
typealias FailureKind = FfiFailureKind
typealias FailureReason = FfiFailureReason

nonisolated enum HotkeyState: Equatable {
    case notStarted, active(HotkeyTapKind), failed(FailureReason)
}

nonisolated enum LastDelivery: Equatable {
    case pasted, clipboard(reason: FailureReason?), failed(reason: FailureReason), none
}

nonisolated struct LastDictation: Equatable {
    var atMs: UInt64
    var outcome: DictationOutcome
    var audioMs: UInt32
    var sttMs: UInt32?
    var polishMs: UInt32?
    var deliverMs: UInt32?
    var releaseToInsertMs: UInt32?
    var charCount: UInt32
    var delivery: LastDelivery
    var errorReason: FailureReason?
}

nonisolated struct DiagnosticsSnapshot: Equatable {
    var process: DiagnosticsProcess
    var microphone: PermissionState
    var accessibilityTrusted: Bool
    var listenEventAccess: Bool
    var postEventAccess: Bool
    var secureKeyboardInput: Bool
    var hotkey: HotkeyState
    var tapReceivedEvent: Bool
    var tapReenableCount: UInt64
    var speechModel: ModelId?
    var speechModelLoaded: Bool
    var lastDictation: LastDictation?
}

nonisolated struct PreviewResult: Codable {
    let text: String
    let fallback: String?
}

nonisolated enum EngineStatus: Equatable, Codable {
    case needsPermission(PermissionKind), noModel, loadingModel(ModelId), ready
    case recording(RecordingTrigger), transcribing, polishing, delivering
}

nonisolated enum EngineEvent: Codable {
    case statusChanged(EngineStatus), audioLevel(AudioLevel), partialText(String)
    case dictationFinished(HistoryEntry), downloadProgress(DownloadProgress), error(String)
    /// A dictation that was not pasted was saved to History. It can arrive after the next dictation started.
    case dictationSaved(HistoryEntry)
    /// Not pasted and not in History: this is the last copy of the words.
    case dictationUnsaved(HistoryEntry)
    /// The user corrected a name in the text Onset had just pasted. Never sent while a dictation runs.
    case wordLearned(LearnedWord)
    /// Undo in the recording bar took a learned word out again.
    case learnedWordUndone
    /// The style of the dictation under way, once the app it goes to is known.
    case styleChosen(StyleChoice)
    /// The answer to `refreshAccess`, by its number. In order with the status events around it.
    case accessRead(Int, Access)
    /// The app updater state changed in the owner process.
    case updateStateChanged(UpdateState)
}

// The store owns the snapshots. Observers deliver events in order on the main actor.
@MainActor protocol EngineClient: AnyObject {
    var isDemo: Bool { get }
    var status: EngineStatus { get }
    func shutdown() throws
    var observer: ((EngineEvent) -> Void)? { get set }
    var settings: Settings { get }
    func updateSettings(_ settings: Settings) throws
    /// The mode Auto uses, or would use, in the app in front.
    func autoHere() async throws -> StyleChoice
    func createMode(_ mode: Mode) throws
    func updateMode(_ mode: Mode) throws
    func deleteMode(_ id: ModeId) throws
    var vocabulary: [VocabEntry] { get throws }
    func createWord(_ entry: VocabEntry) throws
    func updateWord(_ entry: VocabEntry) throws
    func deleteWord(_ id: VocabId) throws
    func learnCorrection(_ id: HistoryId, heard: String, replacement: String) throws -> VocabEntry
    /// Takes out exactly what `wordLearned` told.
    func undoLearned(_ word: LearnedWord) throws
    /// The newest dictations first, at most `limit` of them.
    /// The newest dictations matching `search`, older than `before` when it is given.
    func history(search: String, before: HistoryId?, limit: Int?) throws -> [HistoryEntry]
    func deleteHistory(_ id: HistoryId) throws
    func clearHistory() throws
    func models() throws -> (catalog: [ModelSpec], installed: [InstalledModel], diskBytes: UInt64)
    func download(_ model: ModelSpec) throws
    func cancelDownload(_ id: ModelId) throws
    func deleteModel(_ id: ModelId) throws
    func lookup(_ link: String) async throws -> [ModelCandidate]
    func inspect(_ candidate: ModelCandidate, kind: ModelKind) async throws -> ModelSpec
    func searchModels(_ query: String) async throws -> [String]
    func importModel(_ path: String) async throws -> ModelKind
    func selectModel(_ id: ModelId) throws
    func createProvider(_ provider: ProviderConfig) throws
    func updateProvider(_ provider: ProviderConfig) throws
    func deleteProvider(_ id: ProviderId) throws
    func testConnection(_ id: ProviderId) async throws -> ConnectionVerdict
    func saveAPIKey(_ key: String, for ref: SecretRef) throws
    func polish(_ text: String, mode: ModeId) async throws -> PreviewResult
    func check(_ permission: PermissionKind) -> PermissionState
    func request(_ permission: PermissionKind) async throws -> PermissionState
    func openSettings(_ kind: PermissionKind) throws
    /// Asks for every permission and the status, and turns the shortcut on when it may be.
    /// Returns at once. The answer is `accessRead` with this number.
    func refreshAccess(_ number: Int)
    /// Every permission and the status, each permission asked for once.
    func readAccess() async throws -> Access
    var microphones: [AudioDevice] { get throws }
    func setPaused(_ paused: Bool) throws
    func setShortcutSuspended(_ suspended: Bool) throws
    func armHotkey() async throws
    func disarmHotkey() async throws
    /// Turns the shortcut off, unless a dictation is in progress or not yet in History. Returns whether it did.
    func stopIfNothingWaits() async throws -> Bool
    func ensureHotkeyActive() async throws
    /// Another app came to the front. The engine gets ready for its style.
    func appInFront(_ bundleId: String?, name: String)
    func fetchStatus() async -> EngineStatus
    func beginDictation(_ trigger: RecordingTrigger) throws
    func endDictation() throws
    func cancelDictation() throws
    func diagnostics() -> DiagnosticsSnapshot
    func diagnosticsJSON() throws -> String
    func logHotkeyArmState(_ state: HotkeyArmState, reason: String?)
    func logUpdate(_ step: FfiUpdateStep, version: String?, reason: String?)
    var buildInfo: BuildInfo { get }
    var updateState: UpdateState { get }
    func checkForUpdates() throws
    func applyUpdate() throws
}

extension EngineClient {
    func refreshAccess(_ number: Int) { observer?(.accessRead(number, accessHere())) }
    func readAccess() async throws -> Access { accessHere() }
    func accessHere() -> Access {
        var access = Access(permissions: [:], status: status)
        for kind in PermissionKind.allCases { access.permissions[kind] = check(kind) }
        do { access.microphones = try microphones } catch { access.problem = error.userMessage }
        return access
    }
    func setShortcutSuspended(_ suspended: Bool) throws { try setPaused(suspended) }
    func armHotkey() async throws { try setPaused(false) }
    func disarmHotkey() async throws { try setPaused(true) }
    func stopIfNothingWaits() async throws -> Bool { true }
    func ensureHotkeyActive() async throws {}
    func appInFront(_ bundleId: String?, name: String) {}
    func fetchStatus() async -> EngineStatus { status }
    func diagnostics() -> DiagnosticsSnapshot {
        DiagnosticsSnapshot(
            process: .app,
            microphone: check(.microphone),
            accessibilityTrusted: check(.accessibility) == .granted,
            listenEventAccess: check(.inputMonitoring) == .granted,
            postEventAccess: check(.accessibility) == .granted,
            secureKeyboardInput: false,
            hotkey: .notStarted,
            tapReceivedEvent: false,
            tapReenableCount: 0,
            speechModel: settings.speechModel,
            speechModelLoaded: false,
            lastDictation: nil
        )
    }
    func diagnosticsJSON() throws -> String {
        throw EngineFailure(message: "Diagnostics snapshot JSON is unavailable.")
    }
    func logHotkeyArmState(_ state: HotkeyArmState, reason: String? = nil) {}
    func logUpdate(_ step: FfiUpdateStep, version: String?, reason: String?) {}
    var buildInfo: BuildInfo { BuildInfo(InflectCore.buildInfo()) }
    var updateState: UpdateState { .idle }
    func checkForUpdates() throws {}
    func applyUpdate() throws {}
}
