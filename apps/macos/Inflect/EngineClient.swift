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
typealias AppliedStyle = FfiAppliedStyle
typealias StyleChoice = FfiStyleChoice
typealias LearnedWord = FfiLearnedWord
typealias UpdateChannel = FfiUpdateChannel
typealias BuildChannel = FfiBuildChannel
typealias UpdateSettings = FfiUpdateSettings
typealias HelperServer = FfiHelperServer
typealias HelperAlert = FfiHelperAlert
typealias HelperItem = FfiHelperItem
typealias HelperMachine = FfiHelperMachine
typealias HelperTold = FfiHelperTold
typealias HelperTimer = FfiHelperTimer
typealias AgendaItem = FfiAgendaItem
typealias HelperMark = FfiHelperMark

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
typealias ChatGptStatus = FfiChatGptStatus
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
    case chatGpt(model: String, key: SecretRef)
}

nonisolated struct ProviderConfig: Identifiable, Equatable, Codable {
    var id: ProviderId
    var name: String
    var kind: ProviderKind

    /// Runs somewhere else, so words sent to it leave this Mac.
    var isAService: Bool {
        if case .localLlama = kind { false } else { true }
    }
}

typealias HotkeyBinding = FfiHotkeyBinding
typealias Activation = FfiActivation

nonisolated struct PasteBehavior: Codable {
    var pasteAtCursor = true
    var restoreClipboard = true
}

nonisolated struct PasteLast: Codable {
    var enabled = false
    var shortcut = HotkeyBinding(modifiers: [.control, .command], key: "V")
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

/// What the helper tells. The connected machines, what was told and the timers are not here: only the resident
/// process writes them, so that no older copy of the settings can bring one back.
nonisolated struct HelperChoice: Codable, Equatable {
    var waiting = true
    var finished = true
    var failed = true
    var calendar = false
    var events = true
    var flights = true
    var evening = true
    var reminders = false
    var due = true
    var today = true
    var brief = false
    var talk = false
    var talkShortcut = HotkeyBinding(modifiers: [.rightCommand], key: nil)
    /// The connected service that may answer questions.
    var answers: ProviderId?
    var readThreads = false
    var writeThreads = false
    var readWindow = false
    var keepTalks = false
    /// Other apps may use Buddy, and may read the day.
    var serves = false, servesDay = false
    /// The connected web search. Only the engine writes it, with its key.
    var webSearch: String?
    /// The last place the weather was shown for. Only the resident process writes it.
    var weatherPlace: String?

    var record: FfiHelperSettings {
        FfiHelperSettings(waiting: waiting, finished: finished, failed: failed, servers: [],
                          calendar: calendar, events: events, flights: flights, evening: evening,
                          reminders: reminders, due: due, today: today, brief: brief, told: [], timers: [],
                          talk: talk, talkShortcut: talkShortcut, answers: answers?.value,
                          readThreads: readThreads, writeThreads: writeThreads, readWindow: readWindow, keepTalks: keepTalks, serves: serves, servesDay: servesDay, webSearch: webSearch,
                          weatherPlace: weatherPlace)
    }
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
    var pasteLast = PasteLast()
    var warm = WarmPolicy()
    var history = HistoryPolicy()
    var sounds = true
    var launchAtLogin = false
    var learnFromEdits = true
    var smartFormatting = true
    var readScreen = true
    /// The bar's words keep up while the user talks, instead of arriving at pauses.
    var liveWords = true
    /// What others in the room and a television say is left out.
    var ownVoice = false
    /// The connected service that a dictation with an announced slip goes to.
    var fixSlips: ProviderId?
    /// Auto and its rules. The engine supplies both.
    var appStyles = defaultAppStyles()
    /// Update channel and background check policy.
    var updates = defaultUpdateSettings()
    var helper = HelperChoice()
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

typealias PermissionState = FfiPermissionState
typealias RecordingTrigger = FfiRecordingTrigger
typealias AudioDevice = FfiAudioDevice
typealias AudioLevel = FfiAudioLevel
typealias HotkeyArmState = FfiHotkeyArmState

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
    /// The words under way are for Onset itself, the words once they are recognized, and Escape while
    /// nothing is recorded. The resident process keeps all of these to itself.
    case talkStarted, talk(String), escape
    /// The live chat: the microphone is on from the one to the other, and `talk` comes for each thing the user says. The
    /// last words may come after the end, unless it broke off or was given up.
    case chatStarted, chatEnded(answersTheRest: Bool)
    /// The answer to `refreshAccess`, by its number. In order with the status events around it.
    case accessRead(Int, Access)
    /// The app updater state changed in the owner process.
    case updateStateChanged(UpdateState)
    /// The helper has news, or a machine it follows stands otherwise.
    case helperChanged(HelperState)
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
    /// The newest dictations matching `search` first, at most `limit` of them, and older than `before`
    /// when it is given.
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
    /// The web search for questions to Buddy. The key goes to the Keychain and never comes back.
    func connectSearch(key: String) throws
    func disconnectSearch() throws
    func testSearch() async throws -> ConnectionVerdict
    /// The servers with tools for Buddy. A key goes to the Keychain and never comes back.
    var tools: [FfiToolServer] { get throws }
    func lookAtTool(_ new: FfiNewTool) async throws -> FfiToolLook
    func addTool(_ new: FfiNewTool, allowed: [String]) throws -> String
    func changeTool(_ id: String, isOn: Bool, allowed: [String]) throws
    func removeTool(_ id: String) throws
    func testTool(_ id: String) async throws -> FfiToolLook
    func chatgptStatus() async throws -> ChatGptStatus
    /// The page to open in the browser. It can hold a token: never show or log it.
    func startChatgptSignIn(anotherAccount: Bool) async throws -> String
    func cancelChatgptSignIn() async throws
    /// False when OpenAI did not confirm that the sign-in has ended there.
    func disconnectChatgpt() async throws -> Bool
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
    /// A field of Buddy's card has the keyboard, with this before the cursor, or nil when it is elsewhere.
    func ownField(_ beforeCursor: String?)
    /// The user types on the card of the live chat, or an answer came there for them to read.
    func chatGoesOn()
    func fetchStatus() async -> EngineStatus
    func beginDictation(_ trigger: RecordingTrigger) throws
    func endDictation() throws
    func cancelDictation() throws
    func logHotkeyArmState(_ state: HotkeyArmState, reason: String?)
    func logUpdate(_ step: FfiUpdateStep, version: String?, reason: String?)
    /// Buddy had no answer. `reason` has nothing of what was said.
    func logBuddy(_ reason: String)
    var buildInfo: BuildInfo { get }
    var updateState: UpdateState { get }
    func checkForUpdates() throws
    func applyUpdate() throws
    /// The threads of T3 Code that wait, and the connected machines.
    var helper: HelperState { get }
    func askHelper(_ request: HelperRequest) throws
    /// The machines the settings name, for the resident process.
    var helperServers: [HelperServer] { get }
    func saveHelperServers(_ servers: [HelperServer])
    /// What was told from the calendar and the reminders, for the resident process.
    var helperTold: [HelperTold] { get }
    func saveHelperTold(_ told: [HelperTold])
    /// The timers that run, for the resident process.
    var helperTimers: [HelperTimer] { get }
    func saveHelperTimers(_ timers: [HelperTimer])
    /// Asks the service that may answer questions. Its `id` comes back with the answer. `part` gets the text so far
    /// while it comes, and `offer` what a tool would do that waits for `allowTool`.
    func answer(_ question: FfiThreadQuestion, desk: FfiHelperDesk, offer: @escaping @MainActor @Sendable (FfiToolOffer) -> Void, part: @escaping @MainActor @Sendable (String) -> Void) async -> FfiTalkDone
    /// The user clicked, and the desk took it: the call with this number goes out, once.
    func allowTool(_ number: UInt64)
    /// Fetches what a card shows. Its `id` comes back with what was found.
    func look(_ id: UInt64, of: FfiLook, desk: FfiHelperDesk) async -> FfiTalkDone
    /// What is selected in the app in front, as far as the user lets Buddy see it.
    func selection() async -> FfiSelected
    /// Puts `text` in place of `old`, if that is still selected at this place.
    func replaceSelection(place: String, old: String, text: String) async -> FfiReplaced
    /// The bytes of a picture that `look` found.
    func picture(_ id: UInt64, image: String, desk: FfiHelperDesk) async -> Data?
    /// For the next question about the weather that names no place. Nil forgets it.
    func saveWeatherPlace(_ place: String?)
    /// Turns the setting with this id on or off.
    func turn(_ setting: String, on: Bool)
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
    func ownField(_ beforeCursor: String?) {}
    func chatGoesOn() {}
    func fetchStatus() async -> EngineStatus { status }
    func logHotkeyArmState(_ state: HotkeyArmState, reason: String? = nil) {}
    func logUpdate(_ step: FfiUpdateStep, version: String?, reason: String?) {}
    func logBuddy(_ reason: String) {}
    var buildInfo: BuildInfo { BuildInfo(InflectCore.buildInfo()) }
    var updateState: UpdateState { .idle }
    func checkForUpdates() throws {}
    func applyUpdate() throws {}
    var helper: HelperState { HelperState() }
    func askHelper(_ request: HelperRequest) throws {}
    var helperServers: [HelperServer] { [] }
    func saveHelperServers(_ servers: [HelperServer]) {}
    var helperTold: [HelperTold] { [] }
    func saveHelperTold(_ told: [HelperTold]) {}
    var helperTimers: [HelperTimer] { [] }
    func saveHelperTimers(_ timers: [HelperTimer]) {}
    func answer(_ question: FfiThreadQuestion, desk: FfiHelperDesk, offer: @escaping @MainActor @Sendable (FfiToolOffer) -> Void, part: @escaping @MainActor @Sendable (String) -> Void) async -> FfiTalkDone { .notAnswered(id: question.id, why: .off) }
    func allowTool(_ number: UInt64) {}
    func look(_ id: UInt64, of: FfiLook, desk: FfiHelperDesk) async -> FfiTalkDone { .looked(id: id, found: .failed(.failed)) }
    func picture(_ id: UInt64, image: String, desk: FfiHelperDesk) async -> Data? { nil }
    func selection() async -> FfiSelected { .nothing }
    func replaceSelection(place: String, old: String, text: String) async -> FfiReplaced { .failed }
    func saveWeatherPlace(_ place: String?) {}
    func turn(_ setting: String, on: Bool) {}
}
