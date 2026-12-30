// The records and choices of `InflectCore.swift`, with the names and shapes that UniFFI makes for the Rust engine, so that
// the app cannot tell the two engines apart. The names on the wire are those the engine saves its files with.
import Foundation

public struct FfiAccess: Hashable, Sendable {
    public var microphone: FfiPermissionState
    public var accessibility: FfiPermissionState
    public var inputMonitoring: FfiPermissionState
    public var status: FfiEngineStatus

    public init(microphone: FfiPermissionState, accessibility: FfiPermissionState, inputMonitoring: FfiPermissionState, status: FfiEngineStatus) {
        self.microphone = microphone
        self.accessibility = accessibility
        self.inputMonitoring = inputMonitoring
        self.status = status
    }
}

extension FfiAccess: Decodable {
    private enum CodingKeys: CodingKey { case permissions, status }
    private struct Permissions: Decodable { var microphone, accessibility, inputMonitoring: FfiPermissionState }

    public init(from decoder: Decoder) throws {
        let it = try decoder.container(keyedBy: CodingKeys.self)
        let may = try it.decode(Permissions.self, forKey: .permissions)
        self.init(
            microphone: may.microphone, accessibility: may.accessibility, inputMonitoring: may.inputMonitoring,
            status: try it.decode(FfiEngineStatus.self, forKey: .status))
    }
}

/// See `AgendaEvent`.
public struct FfiAgendaEvent: Hashable, Sendable, Encodable {
    public var id: String
    public var title: String
    public var place: String
    public var texts: [String]
    public var start: UInt64
    public var end: UInt64
    public var travelMs: UInt64
    public var allDay: Bool
    public var skipped: Bool

    public init(id: String, title: String, place: String, texts: [String], start: UInt64, end: UInt64, travelMs: UInt64, allDay: Bool, skipped: Bool) {
        self.id = id
        self.title = title
        self.place = place
        self.texts = texts
        self.start = start
        self.end = end
        self.travelMs = travelMs
        self.allDay = allDay
        self.skipped = skipped
    }
}

/// See `AgendaItem`.
public struct FfiAgendaItem: Hashable, Sendable, Codable {
    public var id: String
    public var mark: FfiHelperMark
    public var title: String
    public var when: String
    public var joins: Bool

    public init(id: String, mark: FfiHelperMark, title: String, when: String, joins: Bool) {
        self.id = id
        self.mark = mark
        self.title = title
        self.when = when
        self.joins = joins
    }
}

public struct FfiAgendaOffset: Hashable, Sendable, Encodable {
    public var since: UInt64
    public var seconds: Int32

    public init(since: UInt64, seconds: Int32) {
        self.since = since
        self.seconds = seconds
    }
}

/// See `AgendaReminder`.
public struct FfiAgendaReminder: Hashable, Sendable, Encodable {
    public var id: String
    public var title: String
    public var due: UInt64
    public var wholeDay: Bool

    public init(id: String, title: String, due: UInt64, wholeDay: Bool) {
        self.id = id
        self.title = title
        self.due = due
        self.wholeDay = wholeDay
    }
}

public struct FfiAgendaSpan: Hashable, Sendable, Codable {
    public var from: UInt64
    public var to: UInt64

    public init(from: UInt64, to: UInt64) {
        self.from = from
        self.to = to
    }
}

/// See `AgendaZone`.
public struct FfiAgendaZone: Hashable, Sendable, Encodable {
    public var offsets: [FfiAgendaOffset]
    public var twelveHours: Bool

    public init(offsets: [FfiAgendaOffset], twelveHours: Bool) {
        self.offsets = offsets
        self.twelveHours = twelveHours
    }
}

public struct FfiAppContext: Hashable, Sendable, Codable {
    public var bundleId: String?
    public var appName: String
    public var windowTitle: String?
    public var isSecureField: Bool

    public init(bundleId: String?, appName: String, windowTitle: String?, isSecureField: Bool) {
        self.bundleId = bundleId
        self.appName = appName
        self.windowTitle = windowTitle
        self.isSecureField = isSecureField
    }
}

/// App styles in Settings: the switch and every rule, built-in ones included. Saving them keeps
/// only what differs from the built-in table.
public struct FfiAppStyles: Hashable, Sendable {
    public var enabled: Bool
    public var rules: [FfiStyleRule]

    public init(enabled: Bool, rules: [FfiStyleRule]) {
        self.enabled = enabled
        self.rules = rules
    }
}

extension FfiAppStyles: Codable {
    private enum CodingKeys: CodingKey { case enabled, rules }

    /// Inside the settings there are no rules, see `SettingsOnTheWire`.
    public init(from decoder: Decoder) throws {
        let it = try decoder.container(keyedBy: CodingKeys.self)
        self.init(
            enabled: try it.decode(Bool.self, forKey: .enabled),
            rules: try it.decodeIfPresent([FfiStyleRule].self, forKey: .rules) ?? [])
    }
}

/// The style a rule chose for a dictation.
public struct FfiAppliedStyle: Hashable, Sendable {
    public var style: FfiStyle
    public var ruleId: String
    /// The words went to another app or page than the rule named, so the selected mode's text
    /// went out instead of this style's.
    public var appChanged: Bool

    public init(style: FfiStyle, ruleId: String, appChanged: Bool) {
        self.style = style
        self.ruleId = ruleId
        self.appChanged = appChanged
    }

    enum CodingKeys: String, CodingKey {
        case style, appChanged
        case ruleId = "rule"
    }
}

extension FfiAppliedStyle: Codable {
    public init(from decoder: Decoder) throws {
        let it = try decoder.container(keyedBy: CodingKeys.self)
        self.init(
            style: try it.decode(FfiStyle.self, forKey: .style), ruleId: try it.decode(String.self, forKey: .ruleId),
            appChanged: try it.decodeIfPresent(Bool.self, forKey: .appChanged) ?? false)
    }
}

public struct FfiAudioDevice: Hashable, Sendable, Codable {
    public var id: String
    public var name: String
    public var isDefault: Bool

    public init(id: String, name: String, isDefault: Bool) {
        self.id = id
        self.name = name
        self.isDefault = isDefault
    }
}

public struct FfiAudioLevel: Hashable, Sendable, Codable {
    public var rms: Float
    public var peak: Float

    public init(rms: Float, peak: Float) {
        self.rms = rms
        self.peak = peak
    }
}

public struct FfiAvailableUpdate: Hashable, Sendable {
    public var channel: FfiUpdateChannel
    public var version: String
    public var build: UInt64
    public var commit: String
    public var published: String
    public var notesUrl: String
    public var assetUrl: String
    public var assetSize: UInt64
    public var assetSha256: String
    public var assetFilename: String

    public init(channel: FfiUpdateChannel, version: String, build: UInt64, commit: String, published: String, notesUrl: String, assetUrl: String, assetSize: UInt64, assetSha256: String, assetFilename: String) {
        self.channel = channel
        self.version = version
        self.build = build
        self.commit = commit
        self.published = published
        self.notesUrl = notesUrl
        self.assetUrl = assetUrl
        self.assetSize = assetSize
        self.assetSha256 = assetSha256
        self.assetFilename = assetFilename
    }
}

extension FfiAvailableUpdate: Codable {
    private enum CodingKeys: CodingKey { case channel, version, build, commit, published, notesUrl, asset, assetFilename }
    private struct Asset: Codable { var url: String, size: UInt64, sha256: String }

    public init(from decoder: Decoder) throws {
        let it = try decoder.container(keyedBy: CodingKeys.self)
        let asset = try it.decode(Asset.self, forKey: .asset)
        self.init(
            channel: try it.decode(FfiUpdateChannel.self, forKey: .channel), version: try it.decode(String.self, forKey: .version),
            build: try it.decode(UInt64.self, forKey: .build), commit: try it.decode(String.self, forKey: .commit),
            published: try it.decode(String.self, forKey: .published), notesUrl: try it.decode(String.self, forKey: .notesUrl),
            assetUrl: asset.url, assetSize: asset.size, assetSha256: asset.sha256,
            assetFilename: try it.decode(String.self, forKey: .assetFilename))
    }

    public func encode(to encoder: Encoder) throws {
        var it = encoder.container(keyedBy: CodingKeys.self)
        try it.encode(channel, forKey: .channel)
        try it.encode(version, forKey: .version)
        try it.encode(build, forKey: .build)
        try it.encode(commit, forKey: .commit)
        try it.encode(published, forKey: .published)
        try it.encode(notesUrl, forKey: .notesUrl)
        try it.encode(Asset(url: assetUrl, size: assetSize, sha256: assetSha256), forKey: .asset)
        try it.encode(assetFilename, forKey: .assetFilename)
    }
}

public struct FfiBuildInfo: Hashable, Sendable {
    public var version: String
    public var build: UInt64
    public var channel: FfiBuildChannel
    public var isDev: Bool

    public init(version: String, build: UInt64, channel: FfiBuildChannel, isDev: Bool) {
        self.version = version
        self.build = build
        self.channel = channel
        self.isDev = isDev
    }
}

extension FfiBuildInfo: Decodable {
    private enum CodingKeys: CodingKey { case info, isDev }
    private struct Info: Decodable { var version: String, build: UInt64, channel: FfiBuildChannel }

    public init(from decoder: Decoder) throws {
        let it = try decoder.container(keyedBy: CodingKeys.self)
        let info = try it.decode(Info.self, forKey: .info)
        self.init(version: info.version, build: info.build, channel: info.channel, isDev: try it.decode(Bool.self, forKey: .isDev))
    }
}

public struct FfiChatGptStatus: Hashable, Sendable, Codable {
    public var state: FfiChatGptState
    public var email: String?
    public var knowsAccount: Bool
    public var limitReached: Bool
    public var problem: String?

    public init(state: FfiChatGptState, email: String?, knowsAccount: Bool, limitReached: Bool, problem: String?) {
        self.state = state
        self.email = email
        self.knowsAccount = knowsAccount
        self.limitReached = limitReached
        self.problem = problem
    }
}

public struct FfiDiagnosticsSnapshot: Hashable, Sendable, Decodable {
    public var process: FfiDiagnosticsProcess
    public var microphone: FfiPermissionState
    public var accessibilityTrusted: Bool
    public var listenEventAccess: Bool
    public var postEventAccess: Bool
    public var secureKeyboardInput: Bool
    public var hotkey: FfiHotkeyState
    public var tapReceivedEvent: Bool
    public var tapReenableCount: UInt64
    public var speechModel: String?
    public var speechModelLoaded: Bool
    public var lastDictation: FfiLastDictation?

    public init(process: FfiDiagnosticsProcess, microphone: FfiPermissionState, accessibilityTrusted: Bool, listenEventAccess: Bool, postEventAccess: Bool, secureKeyboardInput: Bool, hotkey: FfiHotkeyState, tapReceivedEvent: Bool, tapReenableCount: UInt64, speechModel: String?, speechModelLoaded: Bool, lastDictation: FfiLastDictation?) {
        self.process = process
        self.microphone = microphone
        self.accessibilityTrusted = accessibilityTrusted
        self.listenEventAccess = listenEventAccess
        self.postEventAccess = postEventAccess
        self.secureKeyboardInput = secureKeyboardInput
        self.hotkey = hotkey
        self.tapReceivedEvent = tapReceivedEvent
        self.tapReenableCount = tapReenableCount
        self.speechModel = speechModel
        self.speechModelLoaded = speechModelLoaded
        self.lastDictation = lastDictation
    }
}

public struct FfiDiskUsage: Hashable, Sendable, Codable {
    public var managedBytes: UInt64
    public var partialBytes: UInt64
    public var externalBytes: UInt64
    public var modelsDirBytes: UInt64
    public var totalBytes: UInt64

    public init(managedBytes: UInt64, partialBytes: UInt64, externalBytes: UInt64, modelsDirBytes: UInt64, totalBytes: UInt64) {
        self.managedBytes = managedBytes
        self.partialBytes = partialBytes
        self.externalBytes = externalBytes
        self.modelsDirBytes = modelsDirBytes
        self.totalBytes = totalBytes
    }
}

public struct FfiDownloadProgress: Hashable, Sendable, Decodable {
    public var modelId: String
    public var downloadedBytes: UInt64
    public var totalBytes: UInt64?
    public var phase: FfiDownloadPhase

    public init(modelId: String, downloadedBytes: UInt64, totalBytes: UInt64?, phase: FfiDownloadPhase) {
        self.modelId = modelId
        self.downloadedBytes = downloadedBytes
        self.totalBytes = totalBytes
        self.phase = phase
    }
}

public struct FfiFailureReason: Hashable, Sendable, Codable {
    public var kind: FfiFailureKind
    public var detail: String

    public init(kind: FfiFailureKind, detail: String) {
        self.kind = kind
        self.detail = detail
    }
}

/// See `HelperAlert`.
public struct FfiHelperAlert: Hashable, Sendable, Codable {
    public var mark: FfiHelperMark
    public var title: String
    public var what: String
    public var line: String
    public var rows: [FfiHelperRow]
    public var button: String
    public var step: FfiHelperStep
    public var canWait: Bool
    public var canStop: Bool
    /// Whose news it is, by the id of its connection. Nil for more than one, and for what is no news.
    public var source: String?

    public init(mark: FfiHelperMark, title: String, what: String, line: String, rows: [FfiHelperRow], button: String, step: FfiHelperStep, canWait: Bool, canStop: Bool, source: String? = nil) {
        self.source = source
        self.mark = mark
        self.title = title
        self.what = what
        self.line = line
        self.rows = rows
        self.button = button
        self.step = step
        self.canWait = canWait
        self.canStop = canStop
    }
}

public struct FfiHelperItem: Hashable, Sendable, Codable {
    public var id: String
    public var place: String
    public var title: String
    public var line: String
    public var time: UInt64

    public init(id: String, place: String, title: String, line: String, time: UInt64) {
        self.id = id
        self.place = place
        self.title = title
        self.line = line
        self.time = time
    }
}

public struct FfiHelperLink: Hashable, Sendable, Codable {
    public var app: String
    public var web: String

    public init(app: String, web: String) {
        self.app = app
        self.web = web
    }
}

/// One connected machine, with the sentence that says how it stands.
public struct FfiHelperMachine: Hashable, Sendable, Codable {
    public var server: String
    public var name: String
    public var line: String
    public var needsSignIn: Bool
    /// The line is about something that does not work.
    public var trouble: Bool

    public init(server: String, name: String, line: String, needsSignIn: Bool, trouble: Bool) {
        self.server = server
        self.name = name
        self.line = line
        self.needsSignIn = needsSignIn
        self.trouble = trouble
    }
}

public struct FfiHelperOrders: Hashable, Sendable, Codable {
    public var `open`: String?
    public var save: [FfiHelperServer]?
    public var restart: Bool
    /// Another app called: `FfiHelperDesk.takeCalls`.
    public var calls: Bool

    public init(`open`: String?, save: [FfiHelperServer]?, restart: Bool, calls: Bool = false) {
        self.open = `open`
        self.save = save
        self.restart = restart
        self.calls = calls
    }
}

public struct FfiHelperRow: Hashable, Sendable, Codable {
    public var when: String
    public var title: String

    public init(when: String, title: String) {
        self.when = when
        self.title = title
    }
}

/// See `Connection` in blood/engine/helper/connections.blood.
public struct FfiConnection: Hashable, Sendable, Codable {
    public var id: String
    public var name: String
    public var state: FfiConnectionState
    public var line: String
    public var action: FfiConnectionAction?

    public init(id: String, name: String, state: FfiConnectionState, line: String, action: FfiConnectionAction?) {
        self.id = id
        self.name = name
        self.state = state
        self.line = line
        self.action = action
    }
}

/// Where a session of Claude Code or Codex is open: the app, by its bundle id, and the folder it works in.
public struct FfiAgentPlace: Hashable, Sendable, Codable {
    public var app: String
    public var folder: String

    public init(app: String, folder: String) {
        self.app = app
        self.folder = folder
    }
}

public struct FfiConnectionAction: Hashable, Sendable, Codable {
    public var step: FfiConnectionStep
    public var label: String

    public init(step: FfiConnectionStep, label: String) {
        self.step = step
        self.label = label
    }
}

public struct FfiConnectionsAround: Hashable, Sendable, Codable {
    public var support: FfiHelperSupport
    public var calendar: FfiAgendaAccess?
    public var reminders: FfiAgendaAccess?
    public var grok: Bool
    public var grokAnswers: Bool
    public var grokBot: Bool
    /// Nil while no web search is connected.
    public var search: FfiSearchKey?

    public init(support: FfiHelperSupport, calendar: FfiAgendaAccess?, reminders: FfiAgendaAccess?, grok: Bool, grokAnswers: Bool, grokBot: Bool, search: FfiSearchKey? = nil) {
        self.support = support
        self.calendar = calendar
        self.reminders = reminders
        self.grok = grok
        self.grokAnswers = grokAnswers
        self.grokBot = grokBot
        self.search = search
    }
}

/// How the key of the web search did when it was last used.
public enum FfiSearchKey: String, Hashable, Sendable, Codable {
    case fine = "Fine"
    case refused = "Refused"
    case noCredit = "NoCredit"
}

/// See `HelperScreen`.
public struct FfiHelperScreen: Hashable, Sendable, Encodable {
    public var free: Bool
    public var barFree: Bool
    public var away: Bool
    public var menuOpen: Bool
    public var idleMs: UInt64

    public init(free: Bool, barFree: Bool, away: Bool, menuOpen: Bool, idleMs: UInt64) {
        self.free = free
        self.barFree = barFree
        self.away = away
        self.menuOpen = menuOpen
        self.idleMs = idleMs
    }
}

public struct FfiHelperServer: Hashable, Sendable, Codable {
    public var server: String
    public var name: String

    public init(server: String, name: String) {
        self.server = server
        self.name = name
    }
}

/// A server with tools that Buddy may use. Its key is in the Keychain and not here.
public struct FfiHelperTool: Hashable, Sendable, Codable {
    public var id: String
    public var name: String
    public var reach: String
    public var keyName: String?
    public var isOn: Bool
    public var allowed: [String]
}

/// What the user typed to connect a server with tools.
public struct FfiNewTool: Hashable, Sendable, Codable {
    public var name: String
    /// An https address, or a command.
    public var reach: String
    /// Empty for a bearer token.
    public var keyName: String
    public var key: String

    public init(name: String, reach: String, keyName: String, key: String) {
        self.name = name
        self.reach = reach
        self.keyName = keyName
        self.key = key
    }
}

/// A connected server with tools, for the Buddy page.
public struct FfiToolServer: Hashable, Sendable, Codable, Identifiable {
    public var id: String
    public var name: String
    /// Its host, or its command.
    public var place: String
    public var isOn: Bool
    /// What Buddy can do with it.
    public var line: String
    public var allowed: [String]

    public init(id: String, name: String, place: String, isOn: Bool, line: String, allowed: [String]) {
        self.id = id
        self.name = name
        self.place = place
        self.isOn = isOn
        self.line = line
        self.allowed = allowed
    }
}

/// One tool of a server.
public struct FfiToolRow: Hashable, Sendable, Codable, Identifiable {
    public var name: String
    public var title: String
    public var about: String
    /// Whether Buddy can use it at all.
    public var canUse: Bool
    /// It does not say that it changes nothing, so he asks each time.
    public var asks: Bool
    public var id: String { name }

    public init(name: String, title: String, about: String, canUse: Bool, asks: Bool = false) {
        self.name = name
        self.title = title
        self.about = about
        self.canUse = canUse
        self.asks = asks
    }
}

/// What a server answered when it was asked for its tools, or in a sentence why it did not.
public struct FfiToolLook: Hashable, Sendable, Codable {
    public var trouble: String?
    public var tools: [FfiToolRow]

    public init(trouble: String?, tools: [FfiToolRow]) {
        self.trouble = trouble
        self.tools = tools
    }
}

public struct FfiHelperSettings: Hashable, Sendable, Codable {
    public var waiting: Bool
    public var finished: Bool
    public var failed: Bool
    public var servers: [FfiHelperServer]
    public var calendar: Bool
    public var events: Bool
    public var flights: Bool
    public var evening: Bool
    public var reminders: Bool
    public var due: Bool
    public var today: Bool
    public var brief: Bool
    public var told: [FfiHelperTold]
    public var timers: [FfiHelperTimer]
    public var talk: Bool
    public var talkShortcut: FfiHotkeyBinding
    /// The service that may answer questions.
    public var answers: String?
    public var readThreads: Bool
    public var writeThreads: Bool
    public var readWindow: Bool
    public var keepTalks: Bool
    /// Other apps may use Buddy, and may read the day.
    public var serves: Bool
    public var servesDay: Bool
    /// The connected web search. Only the engine changes it, with its key.
    public var webSearch: String?
    /// The connected servers with tools. Only the engine changes them, with their keys.
    public var tools: [FfiHelperTool]
    /// The last place the weather was shown for. Only the resident process writes it.
    public var weatherPlace: String?

    public init(waiting: Bool, finished: Bool, failed: Bool, servers: [FfiHelperServer], calendar: Bool, events: Bool, flights: Bool, evening: Bool, reminders: Bool, due: Bool, today: Bool, brief: Bool, told: [FfiHelperTold], timers: [FfiHelperTimer] = [], talk: Bool, talkShortcut: FfiHotkeyBinding, answers: String?, readThreads: Bool, writeThreads: Bool, readWindow: Bool, keepTalks: Bool = false, serves: Bool = false, servesDay: Bool = false, webSearch: String?, tools: [FfiHelperTool] = [], weatherPlace: String? = nil) {
        self.waiting = waiting
        self.finished = finished
        self.failed = failed
        self.servers = servers
        self.calendar = calendar
        self.events = events
        self.flights = flights
        self.evening = evening
        self.reminders = reminders
        self.due = due
        self.today = today
        self.brief = brief
        self.told = told
        self.timers = timers
        self.talk = talk
        self.talkShortcut = talkShortcut
        self.answers = answers
        self.readThreads = readThreads
        self.writeThreads = writeThreads
        self.readWindow = readWindow
        self.keepTalks = keepTalks
        self.serves = serves
        self.servesDay = servesDay
        self.webSearch = webSearch
        self.tools = tools
        self.weatherPlace = weatherPlace
    }
}

/// A timer that Buddy keeps.
public struct FfiApp: Hashable, Sendable, Codable {
    public var name: String
    public var file: String
    public var path: String

    public init(name: String, file: String, path: String) {
        self.name = name
        self.file = file
        self.path = path
    }
}

/// What Spotlight is asked for, in the folders of the user alone. Made by blood/engine/helper/ask/files.blood.
public struct FfiFileSearch: Hashable, Sendable, Codable {
    /// The name has one of each of these in it.
    public var names: [[String]]
    /// How the name ends, one of them. Empty for every kind.
    public var endings: [String]
    public var onlyFolders: Bool
    public var place: FfiFolder
    public var by: FfiFileTime
    /// 0 for any time.
    public var from: UInt64
    public var until: UInt64

    public init(names: [[String]] = [], endings: [String] = [], onlyFolders: Bool = false, place: FfiFolder = .anywhere, by: FfiFileTime = .used, from: UInt64 = 0, until: UInt64 = 9_007_199_254_740_991) {
        (self.names, self.endings, self.onlyFolders, self.place, self.by, self.from, self.until) = (names, endings, onlyFolders, place, by, from, until)
    }
}

public enum FfiFolder: String, Hashable, Sendable, Codable {
    case anywhere = "Anywhere", home = "Home", downloads = "Downloads", documents = "Documents", desktop = "Desktop", pictures = "Pictures"
    case movies = "Movies", music = "Music", iCloud = "ICloud", applications = "Applications"
}

public enum FfiFileTime: String, Hashable, Sendable, Codable { case added = "Added", changed = "Changed", used = "Used" }

/// A file as Spotlight knows it.
public struct FfiFile: Hashable, Sendable, Codable {
    public var path: String
    /// Its type and all that this is a kind of.
    public var types: [String]
    public var added: UInt64?
    public var changed: UInt64?
    public var used: UInt64?
    public var uses: UInt64
    /// It came from the web.
    public var isDownload: Bool

    public init(path: String, types: [String], added: UInt64? = nil, changed: UInt64? = nil, used: UInt64? = nil, uses: UInt64 = 0, isDownload: Bool = false) {
        (self.path, self.types, self.added, self.changed, self.used, self.uses, self.isDownload) = (path, types, added, changed, used, uses, isDownload)
    }
}

public enum FfiFileWent: String, Hashable, Sendable, Codable { case opened = "Opened", shown = "Shown", failed = "Failed" }

/// An app that runs and has its place in the Dock.
public struct FfiRunning: Hashable, Sendable, Codable {
    public var name: String
    /// Its file, without its ending.
    public var file: String
    public var path: String
    public var isInFront: Bool
    public var isHidden: Bool

    public init(name: String, file: String, path: String, isInFront: Bool = false, isHidden: Bool = false) {
        (self.name, self.file, self.path, self.isInFront, self.isHidden) = (name, file, path, isInFront, isHidden)
    }
}

public enum FfiAppDo: String, Hashable, Sendable, Codable { case hide = "Hide", minimize = "Minimize", quit = "Quit" }

/// `waits`: it was asked to quit and is still open.
public enum FfiAppWent: String, Hashable, Sendable, Codable { case done = "Done", waits = "Waits", failed = "Failed" }

public struct FfiHelperTimer: Hashable, Sendable, Codable {
    public var id: UInt64
    public var name: String
    public var ends: UInt64
    public var lengthMs: UInt64

    public init(id: UInt64, name: String, ends: UInt64, lengthMs: UInt64) {
        self.id = id
        self.name = name
        self.ends = ends
        self.lengthMs = lengthMs
    }
}

public struct FfiHelperTold: Hashable, Sendable, Codable {
    public var key: UInt64
    public var at: UInt64
    public var again: UInt64?
    public var own: Bool

    public init(key: UInt64, at: UInt64, again: UInt64?, own: Bool) {
        self.key = key
        self.at = at
        self.again = again
        self.own = own
    }
}

/// See `HelperView`.
public struct FfiHelperView: Hashable, Sendable, Codable {
    public var machines: [FfiHelperMachine]
    public var attempt: FfiHelperAttempt?
    public var notRevoked: Bool
    public var waiting: [FfiHelperItem]
    public var coming: [FfiAgendaItem]
    public var alert: FfiHelperAlert?
    public var heldBack: Bool
    public var wakeAt: UInt64?
    public var wantsSomebody: Bool
    public var readAgain: Bool
    public var told: [FfiHelperTold]?

    public init(machines: [FfiHelperMachine], attempt: FfiHelperAttempt?, notRevoked: Bool, waiting: [FfiHelperItem], coming: [FfiAgendaItem], alert: FfiHelperAlert?, heldBack: Bool, wakeAt: UInt64?, wantsSomebody: Bool, readAgain: Bool, told: [FfiHelperTold]?) {
        self.machines = machines
        self.attempt = attempt
        self.notRevoked = notRevoked
        self.waiting = waiting
        self.coming = coming
        self.alert = alert
        self.heldBack = heldBack
        self.wakeAt = wakeAt
        self.wantsSomebody = wantsSomebody
        self.readAgain = readAgain
        self.told = told
    }
}

public struct FfiHistoryEntry: Hashable, Sendable {
    public var id: String
    public var createdAt: UInt64
    public var rawText: String
    public var finalText: String
    public var modeId: String
    public var modelId: String
    public var app: FfiAppContext?
    public var audioMs: UInt32
    public var timings: FfiTimings
    public var status: FfiHistoryStatus
    /// A password field was focused at some point of the dictation. The menu hides its words.
    public var sensitive: Bool
    /// The app that kept typing private when the words were not pasted. `None` when the field
    /// itself takes passwords.
    public var blockedBy: String?
    /// The style an app rule chose. `mode_id` is then that style's mode. `None` when the
    /// selected mode applied.
    public var style: FfiAppliedStyle?
    /// How the language model's rewrite went, in words for the user. `None` when the mode asks
    /// for none.
    public var rewrite: String?

    public init(id: String, createdAt: UInt64, rawText: String, finalText: String, modeId: String, modelId: String, app: FfiAppContext?, audioMs: UInt32, timings: FfiTimings, status: FfiHistoryStatus, sensitive: Bool, blockedBy: String?, style: FfiAppliedStyle?, rewrite: String?) {
        self.id = id
        self.createdAt = createdAt
        self.rawText = rawText
        self.finalText = finalText
        self.modeId = modeId
        self.modelId = modelId
        self.app = app
        self.audioMs = audioMs
        self.timings = timings
        self.status = status
        self.sensitive = sensitive
        self.blockedBy = blockedBy
        self.style = style
        self.rewrite = rewrite
    }

    enum CodingKeys: String, CodingKey {
        case id, createdAt, rawText, finalText, app, audioMs, timings, status, sensitive, blockedBy, style
        case modeId = "mode"
        case modelId = "model"
    }
}

extension FfiHistoryEntry: Decodable {
    private enum Outer: CodingKey { case entry, rewrite }

    /// The entry as the engine saves it, with the line about the rewrite beside it.
    public init(from decoder: Decoder) throws {
        let outer = try decoder.container(keyedBy: Outer.self)
        let it = try outer.nestedContainer(keyedBy: CodingKeys.self, forKey: .entry)
        self.init(
            id: try it.decode(String.self, forKey: .id), createdAt: try it.decode(UInt64.self, forKey: .createdAt),
            rawText: try it.decode(String.self, forKey: .rawText), finalText: try it.decode(String.self, forKey: .finalText),
            modeId: try it.decode(String.self, forKey: .modeId), modelId: try it.decode(String.self, forKey: .modelId),
            app: try it.decodeIfPresent(FfiAppContext.self, forKey: .app), audioMs: try it.decode(UInt32.self, forKey: .audioMs),
            timings: try it.decode(FfiTimings.self, forKey: .timings), status: try it.decode(FfiHistoryStatus.self, forKey: .status),
            sensitive: try it.decodeIfPresent(Bool.self, forKey: .sensitive) ?? false,
            blockedBy: try it.decodeIfPresent(String.self, forKey: .blockedBy),
            style: try it.decodeIfPresent(FfiAppliedStyle.self, forKey: .style),
            rewrite: try outer.decodeIfPresent(String.self, forKey: .rewrite))
    }
}

public struct FfiHistoryPolicy: Hashable, Sendable, Codable {
    public var enabled: Bool
    public var maxEntries: UInt32?
    public var retentionDays: UInt32?

    public init(enabled: Bool, maxEntries: UInt32?, retentionDays: UInt32?) {
        self.enabled = enabled
        self.maxEntries = maxEntries
        self.retentionDays = retentionDays
    }
}

public struct FfiHistoryQuery: Hashable, Sendable, Encodable {
    public var search: String?
    public var modeId: String?
    public var limit: UInt32?
    public var offset: UInt32?
    /// Only entries saved before this one: the page after a page that ended with it.
    public var beforeId: String?

    public init(search: String?, modeId: String?, limit: UInt32?, offset: UInt32?, beforeId: String?) {
        self.search = search
        self.modeId = modeId
        self.limit = limit
        self.offset = offset
        self.beforeId = beforeId
    }

    enum CodingKeys: String, CodingKey {
        case search, limit, offset
        case modeId = "mode"
        case beforeId = "before"
    }
}

public struct FfiHotkeyBinding: Hashable, Sendable, Codable {
    public var modifiers: [FfiModifier]
    public var key: String?

    public init(modifiers: [FfiModifier], key: String?) {
        self.modifiers = modifiers
        self.key = key
    }
}

public struct FfiHuggingFaceCandidate: Hashable, Sendable, Codable {
    public var repo: String
    public var revision: String
    public var filename: String
    public var sizeBytes: UInt64
    public var sha256: String?
    public var downloadUrl: String
    public var license: String
    public var languages: [String]

    public init(repo: String, revision: String, filename: String, sizeBytes: UInt64, sha256: String?, downloadUrl: String, license: String, languages: [String]) {
        self.repo = repo
        self.revision = revision
        self.filename = filename
        self.sizeBytes = sizeBytes
        self.sha256 = sha256
        self.downloadUrl = downloadUrl
        self.license = license
        self.languages = languages
    }
}

public struct FfiHuggingFaceRepo: Hashable, Sendable, Codable {
    public var repo: String
    public var pinnedRevision: String
    public var license: String
    public var languages: [String]
    public var pipelineTag: String?
    public var libraryName: String?
    public var candidates: [FfiHuggingFaceCandidate]
    public var selected: FfiHuggingFaceCandidate?

    public init(repo: String, pinnedRevision: String, license: String, languages: [String], pipelineTag: String?, libraryName: String?, candidates: [FfiHuggingFaceCandidate], selected: FfiHuggingFaceCandidate?) {
        self.repo = repo
        self.pinnedRevision = pinnedRevision
        self.license = license
        self.languages = languages
        self.pipelineTag = pipelineTag
        self.libraryName = libraryName
        self.candidates = candidates
        self.selected = selected
    }
}

public struct FfiHuggingFaceSearchResult: Hashable, Sendable, Codable {
    public var repo: String
    public var downloads: UInt64
    public var likes: UInt64
    public var pipelineTag: String?
    public var license: String?
    public var gated: Bool

    public init(repo: String, downloads: UInt64, likes: UInt64, pipelineTag: String?, license: String?, gated: Bool) {
        self.repo = repo
        self.downloads = downloads
        self.likes = likes
        self.pipelineTag = pipelineTag
        self.license = license
        self.gated = gated
    }
}

public struct FfiInstalledModel: Hashable, Sendable, Codable {
    public var spec: FfiModelSpec
    public var path: String
    public var sizeBytes: UInt64
    public var sha256: String?
    public var installedAt: UInt64

    public init(spec: FfiModelSpec, path: String, sizeBytes: UInt64, sha256: String?, installedAt: UInt64) {
        self.spec = spec
        self.path = path
        self.sizeBytes = sizeBytes
        self.sha256 = sha256
        self.installedAt = installedAt
    }
}

/// What the menu "Language" shows for one speech model.
public struct FfiLanguageMenu: Hashable, Sendable, Codable {
    public var choices: [FfiSettingChoice]
    public var current: String
    public var note: String?

    public init(choices: [FfiSettingChoice], current: String, note: String?) {
        self.choices = choices
        self.current = current
        self.note = note
    }
}

/// What the language models on this computer can do.
public struct FfiLanguageModels: Hashable, Sendable, Codable {
    /// The one that edits in Clean and Professional. One made for dictation leaves the modes the
    /// user wrote to another that is installed.
    public var inUse: String?
    /// What the page Models says about them.
    public var about: String
    /// What a mode says that needs one, while none follows its instructions.
    public var needed: String?

    public init(inUse: String?, about: String, needed: String?) {
        self.inUse = inUse
        self.about = about
        self.needed = needed
    }
}

public struct FfiLastDictation: Hashable, Sendable, Decodable {
    public var atMs: UInt64
    public var outcome: FfiDictationOutcome
    public var audioMs: UInt32
    public var sttMs: UInt32?
    public var polishMs: UInt32?
    public var deliverMs: UInt32?
    public var releaseToInsertMs: UInt32?
    public var charCount: UInt32
    public var delivery: FfiLastDelivery
    public var errorReason: FfiFailureReason?

    public init(atMs: UInt64, outcome: FfiDictationOutcome, audioMs: UInt32, sttMs: UInt32?, polishMs: UInt32?, deliverMs: UInt32?, releaseToInsertMs: UInt32?, charCount: UInt32, delivery: FfiLastDelivery, errorReason: FfiFailureReason?) {
        self.atMs = atMs
        self.outcome = outcome
        self.audioMs = audioMs
        self.sttMs = sttMs
        self.polishMs = polishMs
        self.deliverMs = deliverMs
        self.releaseToInsertMs = releaseToInsertMs
        self.charCount = charCount
        self.delivery = delivery
        self.errorReason = errorReason
    }
}

/// What Onset learned from a correction in the text field, and what Undo takes back.
public struct FfiLearnedWord: Hashable, Sendable, Codable {
    public var entryId: String
    public var term: String
    public var heard: String
    /// The word is new in Vocabulary. Otherwise only `heard` was added to it.
    public var created: Bool

    public init(entryId: String, term: String, heard: String, created: Bool) {
        self.entryId = entryId
        self.term = term
        self.heard = heard
        self.created = created
    }
}

public struct FfiMode: Hashable, Sendable, Codable {
    public var id: String
    public var name: String
    public var kind: FfiModeKind
    public var polish: FfiPolishBackend

    public init(id: String, name: String, kind: FfiModeKind, polish: FfiPolishBackend) {
        self.id = id
        self.name = name
        self.kind = kind
        self.polish = polish
    }
}

public struct FfiModelBenchmarks: Hashable, Sendable, Codable {
    public var label: String?
    public var wordErrors: UInt32?
    public var referenceWords: UInt32?
    public var medianInferMs: UInt32?

    public init(label: String?, wordErrors: UInt32?, referenceWords: UInt32?, medianInferMs: UInt32?) {
        self.label = label
        self.wordErrors = wordErrors
        self.referenceWords = referenceWords
        self.medianInferMs = medianInferMs
    }
}

public struct FfiModelCapabilities: Hashable, Sendable, Codable {
    public var vocabularyHints: Bool
    public var wordTimings: Bool
    public var streaming: Bool

    public init(vocabularyHints: Bool, wordTimings: Bool, streaming: Bool) {
        self.vocabularyHints = vocabularyHints
        self.wordTimings = wordTimings
        self.streaming = streaming
    }
}

public struct FfiModelLicense: Hashable, Sendable, Codable {
    public var about: String
    public var read: String
    public var page: String

    public init(about: String, read: String, page: String) {
        self.about = about
        self.read = read
        self.page = page
    }
}

public struct FfiModelList: Hashable, Sendable, Codable {
    public var catalog: [FfiModelSpec]
    public var installed: [FfiInstalledModel]

    public init(catalog: [FfiModelSpec], installed: [FfiInstalledModel]) {
        self.catalog = catalog
        self.installed = installed
    }
}

public struct FfiModelSpec: Hashable, Sendable, Codable {
    public var id: String
    public var kind: FfiModelKind
    public var name: String
    public var source: FfiModelSource
    public var sha256: String?
    public var sizeBytes: UInt64
    public var license: String
    public var languages: [String]
    public var capabilities: FfiModelCapabilities
    public var description: String?
    public var recommended: Bool
    public var benchmarks: FfiModelBenchmarks?

    public init(id: String, kind: FfiModelKind, name: String, source: FfiModelSource, sha256: String?, sizeBytes: UInt64, license: String, languages: [String], capabilities: FfiModelCapabilities, description: String?, recommended: Bool, benchmarks: FfiModelBenchmarks?) {
        self.id = id
        self.kind = kind
        self.name = name
        self.source = source
        self.sha256 = sha256
        self.sizeBytes = sizeBytes
        self.license = license
        self.languages = languages
        self.capabilities = capabilities
        self.description = description
        self.recommended = recommended
        self.benchmarks = benchmarks
    }
}

/// What the row of "Write only my voice" says.
public struct FfiOwnVoiceAbout: Hashable, Sendable, Codable {
    public var help: String
    /// Whether the setting can do anything with the speech model in use.
    public var available: Bool
    /// The model it needs, in the catalog and among the installed ones.
    public var modelId: String

    public init(help: String, available: Bool, modelId: String) {
        self.help = help
        self.available = available
        self.modelId = modelId
    }
}

public struct FfiPasteBehavior: Hashable, Sendable, Codable {
    public var pasteAtCursor: Bool
    public var restoreClipboard: Bool

    public init(pasteAtCursor: Bool, restoreClipboard: Bool) {
        self.pasteAtCursor = pasteAtCursor
        self.restoreClipboard = restoreClipboard
    }
}

public struct FfiPasteLast: Hashable, Sendable, Codable {
    public var enabled: Bool
    public var shortcut: FfiHotkeyBinding

    public init(enabled: Bool, shortcut: FfiHotkeyBinding) {
        self.enabled = enabled
        self.shortcut = shortcut
    }
}

public struct FfiPolishRun: Hashable, Sendable, Codable {
    public var rawText: String
    public var finalText: String
    public var modeId: String
    public var usedLlm: Bool
    public var fallbackReason: String?
    public var rulesMs: UInt32
    public var llmMs: UInt32?
    public var totalMs: UInt32

    public init(rawText: String, finalText: String, modeId: String, usedLlm: Bool, fallbackReason: String?, rulesMs: UInt32, llmMs: UInt32?, totalMs: UInt32) {
        self.rawText = rawText
        self.finalText = finalText
        self.modeId = modeId
        self.usedLlm = usedLlm
        self.fallbackReason = fallbackReason
        self.rulesMs = rulesMs
        self.llmMs = llmMs
        self.totalMs = totalMs
    }
}

public struct FfiProviderConfig: Hashable, Sendable, Codable {
    public var id: String
    public var name: String
    public var kind: FfiProviderKind

    public init(id: String, name: String, kind: FfiProviderKind) {
        self.id = id
        self.name = name
        self.kind = kind
    }
}

public struct FfiProviderPreset: Hashable, Sendable {
    public var id: String
    public var name: String
    public var baseUrl: String
    public var defaultModel: String
    public var requiresApiKey: Bool
    public var `protocol`: FfiProviderProtocol

    public init(id: String, name: String, baseUrl: String, defaultModel: String, requiresApiKey: Bool, `protocol`: FfiProviderProtocol) {
        self.id = id
        self.name = name
        self.baseUrl = baseUrl
        self.defaultModel = defaultModel
        self.requiresApiKey = requiresApiKey
        self.protocol = `protocol`
    }
}

extension FfiProviderPreset: Decodable {
    private enum CodingKeys: String, CodingKey { case preset, proto = "protocol" }
    private struct Preset: Decodable { var id, name, baseUrl, defaultModel: String, requiresApiKey: Bool }

    public init(from decoder: Decoder) throws {
        let it = try decoder.container(keyedBy: CodingKeys.self)
        let preset = try it.decode(Preset.self, forKey: .preset)
        self.init(
            id: preset.id, name: preset.name, baseUrl: preset.baseUrl, defaultModel: preset.defaultModel,
            requiresApiKey: preset.requiresApiKey, protocol: try it.decode(FfiProviderProtocol.self, forKey: .proto))
    }
}

public struct FfiSettingChoice: Hashable, Sendable, Codable {
    public var id: String
    public var label: String

    public init(id: String, label: String) {
        self.id = id
        self.label = label
    }
}

public struct FfiSettingDescriptor: Hashable, Sendable {
    public var id: String
    public var group: FfiSettingGroup
    public var groupLabel: String
    public var label: String
    public var help: String
    public var kind: FfiSettingKind
    public var defaultValue: FfiSettingValue
    public var platforms: [FfiSettingPlatform]

    public init(id: String, group: FfiSettingGroup, groupLabel: String, label: String, help: String, kind: FfiSettingKind, defaultValue: FfiSettingValue, platforms: [FfiSettingPlatform]) {
        self.id = id
        self.group = group
        self.groupLabel = groupLabel
        self.label = label
        self.help = help
        self.kind = kind
        self.defaultValue = defaultValue
        self.platforms = platforms
    }

    enum CodingKeys: String, CodingKey {
        case id, group, label, help, kind, platforms
        case defaultValue = "default"
    }
}

extension FfiSettingDescriptor: Decodable {
    private enum Outer: CodingKey { case descriptor, groupLabel }

    public init(from decoder: Decoder) throws {
        let outer = try decoder.container(keyedBy: Outer.self)
        let it = try outer.nestedContainer(keyedBy: CodingKeys.self, forKey: .descriptor)
        self.init(
            id: try it.decode(String.self, forKey: .id), group: try it.decode(FfiSettingGroup.self, forKey: .group),
            groupLabel: try outer.decode(String.self, forKey: .groupLabel), label: try it.decode(String.self, forKey: .label),
            help: try it.decode(String.self, forKey: .help), kind: try it.decode(FfiSettingKind.self, forKey: .kind),
            defaultValue: try it.decode(FfiSettingValue.self, forKey: .defaultValue),
            platforms: try it.decode([FfiSettingPlatform].self, forKey: .platforms))
    }
}

public struct FfiSettings: Hashable, Sendable, Codable {
    public var hotkey: FfiHotkeyBinding
    public var activation: FfiActivation
    public var micDevice: String?
    public var speechModel: String?
    public var spokenLanguage: String?
    public var mode: String
    public var modeForOtherApps: String?
    public var modes: [FfiMode]
    public var providers: [FfiProviderConfig]
    public var paste: FfiPasteBehavior
    public var pasteLast: FfiPasteLast
    public var warm: FfiWarmPolicy
    public var history: FfiHistoryPolicy
    public var llmTimeoutMs: UInt32
    public var sounds: Bool
    public var launchAtLogin: Bool
    public var learnFromEdits: Bool
    public var smartFormatting: Bool
    public var readScreen: Bool
    public var appStyles: FfiAppStyles
    public var liveWords: Bool
    public var fixSlips: String?
    public var ownVoice: Bool
    public var updates: FfiUpdateSettings
    public var helper: FfiHelperSettings

    public init(hotkey: FfiHotkeyBinding, activation: FfiActivation, micDevice: String?, speechModel: String?, spokenLanguage: String?, mode: String, modeForOtherApps: String?, modes: [FfiMode], providers: [FfiProviderConfig], paste: FfiPasteBehavior, pasteLast: FfiPasteLast, warm: FfiWarmPolicy, history: FfiHistoryPolicy, llmTimeoutMs: UInt32, sounds: Bool, launchAtLogin: Bool, learnFromEdits: Bool, smartFormatting: Bool, readScreen: Bool, appStyles: FfiAppStyles, liveWords: Bool, fixSlips: String?, ownVoice: Bool, updates: FfiUpdateSettings, helper: FfiHelperSettings) {
        self.hotkey = hotkey
        self.activation = activation
        self.micDevice = micDevice
        self.speechModel = speechModel
        self.spokenLanguage = spokenLanguage
        self.mode = mode
        self.modeForOtherApps = modeForOtherApps
        self.modes = modes
        self.providers = providers
        self.paste = paste
        self.pasteLast = pasteLast
        self.warm = warm
        self.history = history
        self.llmTimeoutMs = llmTimeoutMs
        self.sounds = sounds
        self.launchAtLogin = launchAtLogin
        self.learnFromEdits = learnFromEdits
        self.smartFormatting = smartFormatting
        self.readScreen = readScreen
        self.appStyles = appStyles
        self.liveWords = liveWords
        self.fixSlips = fixSlips
        self.ownVoice = ownVoice
        self.updates = updates
        self.helper = helper
    }
}

/// The settings as they cross. The engine keeps of the app styles only what differs from its table, so all of the rules
/// go beside the settings.
struct SettingsOnTheWire: Codable {
    var settings: FfiSettings
    var rules: [FfiStyleRule]

    init(_ settings: FfiSettings) { (self.settings, rules) = (settings, settings.appStyles.rules) }

    var whole: FfiSettings {
        var settings = settings
        settings.appStyles.rules = rules
        return settings
    }
}

public struct FfiSharedCopy: Hashable, Sendable, Codable {
    public var statusReady = ""
    public var statusPaused = ""
    public var statusListening = ""
    public var statusListeningEllipsis = ""
    public var statusTranscribing = ""
    public var statusRewriting = ""
    public var statusInserting = ""
    public var statusCopying = ""
    public var statusNoSpeechModel = ""
    public var statusNoSpeechModelSelected = ""
    public var confirmTextInserted = ""
    public var confirmCopiedToClipboard = ""
    public var copy = ""
    public var historyStatusNotPasted = ""
    public var modeAuto = ""
    public var modeAutoAbout = ""
    public var autoApps = ""
    public var autoAppsShow = ""
    public var autoAppsHide = ""
    public var autoOtherApps = ""
    public var autoAsOtherApps = ""
    public var autoAddApp = ""
    public var autoAddAppAbout = ""
    public var autoChooseApp = ""
    public var autoNoApps = ""
    public var historyStatusCancelled = ""
    public var historyOff = ""
    public var historyEmptyPaste = ""
    public var historyEmptyCopy = ""
    public var undo = ""
    public var learnNeedsHistory = ""
    public var fixSlipsOff = ""
    public var pasteLastRecord = ""
    public var fixSlipsConnect = ""
    public var languageModelOffer = ""
    public var languageModelWithout = ""
    public var languageModelKeepsText = ""
    public var modelsSpeech = ""
    public var modelsRewriting = ""
    public var modelsServices = ""
    public var fixSlipsOn = ""
    public var fixSlipsPaused = ""
    public var fixSlipsSay = ""
    public var fixSlipsType = ""
    public var fixSlipsSpoken = ""
    public var fixSlipsWritten = ""
    public var modelChange = ""
    public var modelShowLess = ""
    public var modelUse = ""
    public var modelDownload = ""
    public var rewritingTimes = ""
    public var modelInUse = ""
    public var modelDelete = ""
    public var modelDeleteAbout = ""
    public var serviceSettings = ""
    public var serviceManage = ""
    public var serviceSetup = ""
    public var serviceKeyAbout = ""
    public var serviceAdvanced = ""
    public var serviceConnectOne = ""
    public var serviceConnectAnother = ""
    public var serviceChoose = ""
    public var serviceConnect = ""
    public var serviceDisconnect = ""
    public var serviceDisconnectAbout = ""
    public var serviceUrl = ""
    public var serviceKey = ""
    public var serviceKeepKey = ""
    public var serviceModel = ""
    public var serviceNeedsUrl = ""
    public var serviceNeedsKey = ""
    public var serviceNeedsModel = ""
    public var serviceTest = ""
    public var serviceTesting = ""
    public var serviceTestName = ""
    public var serviceTestAbout = ""
    public var serviceTestSaveFirst = ""
    public var serviceTestPassed = ""
    public var serviceBadKey = ""
    public var serviceWrongModel = ""
    public var serviceUnreachable = ""
    public var serviceConnected = ""
    public var chatgptPlanLimits = ""
    public var serviceNotAvailable = ""
    public var chatgptContinue = ""
    public var chatgptAbout = ""
    public var chatgptSignedOut = ""
    public var browserAgain = ""
    public var chatgptWaiting = ""
    public var chatgptWaitingAbout = ""
    public var chatgptPlanOff = ""
    public var chatgptPlanOffAbout = ""
    public var chatgptAllowPlan = ""
    public var chatgptSignInAgain = ""
    public var chatgptSignInAgainAbout = ""
    public var chatgptOtherAccount = ""
    public var chatgptManageUsage = ""
    public var chatgptUsagePage = ""
    public var chatgptLimit = ""
    public var chatgptLimitAbout = ""
    public var chatgptSlipsCost = ""
    public var chatgptTestAbout = ""
    public var chatgptNotRevoked = ""
    public var micNotConnected = ""
    public var updateReady = ""
    public var updateNow = ""
    public var updateRestart = ""
    public var updateOpenReleases = ""
    public var updateDictationUnsaved = ""
    public var updateCurrent = ""
    public var updateStuck = ""
    public var updateGoesOn = ""
    public var updateRestarts = ""
    public var updateLater = ""
    public var updateClose = ""
    public var helperWaits = ""
    public var helperOpen = ""
    public var helperShow = ""
    public var helperLater = ""
    public var helperWaiting = ""
    public var helperAbout = ""
    public var helperConnect = ""
    public var helperConnectTitle = ""
    public var helperConnectAnother = ""
    public var helperOpenApp = ""
    public var helperAddress = ""
    public var helperAddressExample = ""
    public var toolAsks = ""
    public var searchKeyAbout = ""
    public var searchGetKey = ""
    public var searchKeyPage = ""
    public var searchTestAbout = ""
    public var searchDisconnectAbout = ""
    public var connectionSearch = ""
    public var helperAddressAbout = ""
    public var helperAsking = ""
    public var helperInBrowser = ""
    public var helperInBrowserAbout = ""
    public var helperSignInAgain = ""
    public var helperAlerts = ""
    public var helperAlertsAbout = ""
    public var connectionClaudeCode = ""
    public var connectionCodex = ""
    public var helperDisconnectAbout = ""
    public var helperNotRevoked = ""
    public var helperOldSystem = ""
    public var helperNotBuilt = ""
    public var agendaJoin = ""
    public var agendaDone = ""
    public var agendaStop = ""
    public var agendaMore = ""
    public var agendaComing = ""
    public var agendaAbout = ""
    public var agendaAllow = ""
    public var agendaSystemSettings = ""
    public var agendaAsking = ""
    public var agendaCalendarUnasked = ""
    public var agendaCalendarRefused = ""
    public var agendaCalendarLimited = ""
    public var agendaRemindersUnasked = ""
    public var agendaRemindersRefused = ""
    public var agendaNotDone = ""
    public var askThinking = ""
    public var buddyName = ""
    public var buddyKeepOpen = ""
    public var buddyUnpin = ""
    public var buddyFollowUp = ""
    public var chatField = ""
    public var buddySend = ""
    public var buddyAnswering = ""
    public var talkToOnset = ""
    public var talkRecord = ""
    public var answersAbout = ""
    public var answersConnect = ""
    public var answersOther = ""
    public var answersOn = ""
}

public struct FfiStagedUpdate: Hashable, Sendable, Codable {
    public var channel: FfiUpdateChannel
    public var version: String
    public var build: UInt64
    public var commit: String
    public var notesUrl: String
    public var assetPath: String
    public var size: UInt64
    public var sha256: String

    public init(channel: FfiUpdateChannel, version: String, build: UInt64, commit: String, notesUrl: String, assetPath: String, size: UInt64, sha256: String) {
        self.channel = channel
        self.version = version
        self.build = build
        self.commit = commit
        self.notesUrl = notesUrl
        self.assetPath = assetPath
        self.size = size
        self.sha256 = sha256
    }
}

/// Sent once per dictation on Auto, shortly after the key goes down.
public struct FfiStyleChoice: Hashable, Sendable, Codable {
    /// The app the words go to, when it could be read.
    public var appName: String?
    /// The style a rule chose; `None` when the selected mode applies.
    public var style: FfiAppliedStyle?
    /// The mode the dictation is written in: "professional", "casual", "prompt", or the selected
    /// mode's id.
    public var modeId: String

    public init(appName: String?, style: FfiAppliedStyle?, modeId: String) {
        self.appName = appName
        self.style = style
        self.modeId = modeId
    }

    enum CodingKeys: String, CodingKey {
        case appName, style
        case modeId = "mode"
    }
}

/// One rule of the app styles table, as Settings lists it.
public struct FfiStyleRule: Hashable, Sendable, Codable {
    /// A built-in rule's id, or the app's own for a rule the user added ("app:<bundle id>").
    public var id: String
    public var name: String
    public var style: FfiStyle
    public var enabled: Bool
    /// Bundle ids (Mac), AppUserModelIDs or exe names (Windows). A trailing `*` matches any ending.
    public var apps: [String]
    /// Pages in a browser, by the name that ends the page title. Built-in rules only.
    public var sites: [String]
    /// A built-in rule can be restyled and turned off, not removed; its apps come from the table.
    public var builtIn: Bool

    public init(id: String, name: String, style: FfiStyle, enabled: Bool, apps: [String], sites: [String], builtIn: Bool) {
        self.id = id
        self.name = name
        self.style = style
        self.enabled = enabled
        self.apps = apps
        self.sites = sites
        self.builtIn = builtIn
    }
}

public struct FfiTimings: Hashable, Sendable, Codable {
    public var keyDownToFirstSampleMs: UInt32?
    public var sttMs: UInt32?
    public var polishMs: UInt32?
    public var deliverMs: UInt32?
    public var releaseToInsertMs: UInt32?

    public init(keyDownToFirstSampleMs: UInt32?, sttMs: UInt32?, polishMs: UInt32?, deliverMs: UInt32?, releaseToInsertMs: UInt32?) {
        self.keyDownToFirstSampleMs = keyDownToFirstSampleMs
        self.sttMs = sttMs
        self.polishMs = polishMs
        self.deliverMs = deliverMs
        self.releaseToInsertMs = releaseToInsertMs
    }
}

public struct FfiUpdateSettings: Hashable, Sendable, Codable {
    public var channel: FfiUpdateChannel
    public var autoCheck: Bool

    public init(channel: FfiUpdateChannel, autoCheck: Bool) {
        self.channel = channel
        self.autoCheck = autoCheck
    }
}

public struct FfiVocabEntry: Hashable, Sendable, Codable {
    public var id: String
    public var term: String
    public var heardAs: [String]
    public var source: FfiVocabSource
    public var enabled: Bool
    public var hits: UInt32

    public init(id: String, term: String, heardAs: [String], source: FfiVocabSource, enabled: Bool, hits: UInt32) {
        self.id = id
        self.term = term
        self.heardAs = heardAs
        self.source = source
        self.enabled = enabled
        self.hits = hits
    }
}

public struct FfiWarmPolicy: Hashable, Sendable, Codable {
    public var unloadAfterIdleSecs: UInt32?
    public var prerollMs: UInt32

    public init(unloadAfterIdleSecs: UInt32?, prerollMs: UInt32) {
        self.unloadAfterIdleSecs = unloadAfterIdleSecs
        self.prerollMs = prerollMs
    }

    private enum CodingKeys: CodingKey { case unloadAfterIdleSecs, prerollMs }

    /// Never is written as `null`. Without the field the engine takes its default, which is automatic.
    public func encode(to encoder: Encoder) throws {
        var it = encoder.container(keyedBy: CodingKeys.self)
        try it.encode(unloadAfterIdleSecs, forKey: .unloadAfterIdleSecs)
        try it.encode(prerollMs, forKey: .prerollMs)
    }
}

public enum FfiActivation: String, Sendable, Codable {
    case hold = "Hold"
    case toggle = "Toggle"
    case holdAndDoubleTap = "HoldAndDoubleTap"
}

public enum FfiAgendaAccess: String, Sendable, Codable {
    case unasked = "Unasked"
    case asking = "Asking"
    case granted = "Granted"
    case limited = "Limited"
    case refused = "Refused"
}

public enum FfiAgendaLink: Hashable, Sendable {
    case call(web: String)
    case event(id: String, start: UInt64)
    case reminder(id: String)
}

extension FfiAgendaLink: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Call": self = .call(web: try it.field("web"))
        case "Event": self = .event(id: try it.field("id"), start: try it.field("start"))
        case "Reminder": self = .reminder(id: try it.field("id"))
        default: throw it.unknown
        }
    }
}

extension FfiAgendaLink: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case let .call(web): try encoder.variant("Call") { try $0.put("web", web) }
        case let .event(id, start): try encoder.variant("Event") { try $0.put("id", id); try $0.put("start", start) }
        case let .reminder(id): try encoder.variant("Reminder") { try $0.put("id", id) }
        }
    }
}

public enum FfiBuildChannel: String, Sendable, Codable {
    case stable
    case nightly
    case dev
}

public enum FfiChatGptState: Hashable, Sendable {
    case signedOut
    case waitingForBrowser
    case connected(planUse: Bool)
    case signInAgain
}

extension FfiChatGptState: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "SignedOut": self = .signedOut
        case "WaitingForBrowser": self = .waitingForBrowser
        case "Connected": self = .connected(planUse: try it.field("planUse"))
        case "SignInAgain": self = .signInAgain
        default: throw it.unknown
        }
    }
}

extension FfiChatGptState: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .signedOut: try encoder.plain("SignedOut")
        case .waitingForBrowser: try encoder.plain("WaitingForBrowser")
        case let .connected(planUse): try encoder.variant("Connected") { try $0.put("planUse", planUse) }
        case .signInAgain: try encoder.plain("SignInAgain")
        }
    }
}

public enum FfiConnectionVerdict: Hashable, Sendable {
    case works
    case badKey(detail: String)
    case wrongModel(detail: String)
    case unreachable(detail: String)
    case notAvailable(detail: String)
}

extension FfiConnectionVerdict: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Works": self = .works
        case "BadKey": self = .badKey(detail: try it.field("detail"))
        case "WrongModel": self = .wrongModel(detail: try it.field("detail"))
        case "Unreachable": self = .unreachable(detail: try it.field("detail"))
        case "NotAvailable": self = .notAvailable(detail: try it.field("detail"))
        default: throw it.unknown
        }
    }
}

extension FfiConnectionVerdict: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .works: try encoder.plain("Works")
        case let .badKey(detail): try encoder.variant("BadKey") { try $0.put("detail", detail) }
        case let .wrongModel(detail): try encoder.variant("WrongModel") { try $0.put("detail", detail) }
        case let .unreachable(detail): try encoder.variant("Unreachable") { try $0.put("detail", detail) }
        case let .notAvailable(detail): try encoder.variant("NotAvailable") { try $0.put("detail", detail) }
        }
    }
}

public enum FfiDiagnosticsProcess: String, Sendable, Codable {
    case app
    case cli
}

public enum FfiDictationOutcome: String, Sendable, Codable {
    case completed
    case cancelled
    case empty
    case failed
}

public enum FfiDownloadPhase: Hashable, Sendable {
    case resolving
    case downloading
    case verifying
    case completed
    case failed(message: String)
}

extension FfiDownloadPhase: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Resolving": self = .resolving
        case "Downloading": self = .downloading
        case "Verifying": self = .verifying
        case "Completed": self = .completed
        case "Failed": self = .failed(message: try it.field("message"))
        default: throw it.unknown
        }
    }
}

extension FfiDownloadPhase: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .resolving: try encoder.plain("Resolving")
        case .downloading: try encoder.plain("Downloading")
        case .verifying: try encoder.plain("Verifying")
        case .completed: try encoder.plain("Completed")
        case let .failed(message): try encoder.variant("Failed") { try $0.put("message", message) }
        }
    }
}

public enum FfiEngineStatus: Hashable, Sendable {
    case needsPermission(kind: FfiPermissionKind)
    case noModel
    case loadingModel(modelId: String)
    case ready
    case recording(trigger: FfiRecordingTrigger)
    case transcribing
    case polishing
    case delivering
}

extension FfiEngineStatus: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "NeedsPermission": self = .needsPermission(kind: try it.field("0"))
        case "NoModel": self = .noModel
        case "LoadingModel": self = .loadingModel(modelId: try it.field("0"))
        case "Ready": self = .ready
        case "Recording": self = .recording(trigger: try it.field("trigger"))
        case "Transcribing": self = .transcribing
        case "Polishing": self = .polishing
        case "Delivering": self = .delivering
        default: throw it.unknown
        }
    }
}

public enum FfiFailureKind: String, Sendable, Codable {
    case permission
    case noModel = "no_model"
    case audio
    case stt
    case llm
    case delivery
    case io
    case network
    case notImplemented = "not_implemented"
    case other
}

public enum FfiConnectionState: String, Sendable, Codable {
    case notInstalled = "NotInstalled"
    case off = "Off"
    case connecting = "Connecting"
    case on = "On"
    case needsYou = "NeedsYou"
}

public enum FfiConnectionStep: Hashable, Sendable {
    case connect
    case disconnect
    case signIn(server: String)
    case manage
    case allow
    case systemSettings
}

extension FfiConnectionStep: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Connect": self = .connect
        case "Disconnect": self = .disconnect
        case "SignIn": self = .signIn(server: try it.field("server"))
        case "Manage": self = .manage
        case "Allow": self = .allow
        case "SystemSettings": self = .systemSettings
        default: throw it.unknown
        }
    }
}

extension FfiConnectionStep: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .connect: try encoder.plain("Connect")
        case .disconnect: try encoder.plain("Disconnect")
        case let .signIn(server): try encoder.variant("SignIn") { try $0.put("server", server) }
        case .manage: try encoder.plain("Manage")
        case .allow: try encoder.plain("Allow")
        case .systemSettings: try encoder.plain("SystemSettings")
        }
    }
}

public enum FfiHelperSupport: String, Sendable, Codable {
    case ready = "Ready"
    case oldSystem = "OldSystem"
    case notBuilt = "NotBuilt"
}

public enum FfiHelperAttempt: Hashable, Sendable {
    case asking
    case inBrowser
    case refused(why: String)
    case done(name: String)
}

extension FfiHelperAttempt: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Asking": self = .asking
        case "InBrowser": self = .inBrowser
        case "Refused": self = .refused(why: try it.field("why"))
        case "Done": self = .done(name: try it.field("name"))
        default: throw it.unknown
        }
    }
}

extension FfiHelperAttempt: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .asking: try encoder.plain("Asking")
        case .inBrowser: try encoder.plain("InBrowser")
        case let .refused(why): try encoder.variant("Refused") { try $0.put("why", why) }
        case let .done(name): try encoder.variant("Done") { try $0.put("name", name) }
        }
    }
}

public enum FfiHelperMark: String, Sendable, Codable {
    case waiting = "Waiting"
    case finished = "Finished"
    case failed = "Failed"
    case event = "Event"
    case flight = "Flight"
    case evening = "Evening"
    case reminder = "Reminder"
    case off = "Off"
    case asking = "Asking"
    case answer = "Answer"
    case shot = "Shot"
    case list = "List"
    case hint = "Hint"
    case timer = "Timer"
    case app = "App"
}

public enum FfiHelperStep: Hashable, Sendable {
    case `open`(id: String)
    case show
    case join(id: String)
    case event(id: String)
    case done(id: String)
    case undo
    case unmake(id: String)
    case unmakeEvent(id: String)
    case stopTimer(id: UInt64)
    case copy(text: String)
    case reveal(path: String)
    case settings
    case allowReminders
    case allowScreen
    case allowAutomation
    case seeWindow(words: String)
    /// Leaves a reminder as it was: `FfiHelperDesk.takeBack`.
    case takeBack(id: String)
    /// Lets a tool do what the card shows, once: `FfiHelperDesk.allowTool`.
    case useTool(number: UInt64)
    /// Puts this text in place of the selection: `FfiHelperDesk.replace`.
    case replace(text: String)
    /// Opens a page that another app gave. Always https.
    case openPage(address: String)
    case nothing
}

extension FfiHelperStep: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Open": self = .`open`(id: try it.field("id"))
        case "Show": self = .show
        case "Join": self = .join(id: try it.field("id"))
        case "Event": self = .event(id: try it.field("id"))
        case "Done": self = .done(id: try it.field("id"))
        case "Undo": self = .undo
        case "Unmake": self = .unmake(id: try it.field("id"))
        case "UnmakeEvent": self = .unmakeEvent(id: try it.field("id"))
        case "StopTimer": self = .stopTimer(id: try it.field("id"))
        case "Copy": self = .copy(text: try it.field("text"))
        case "Reveal": self = .reveal(path: try it.field("path"))
        case "Settings": self = .settings
        case "AllowReminders": self = .allowReminders
        case "AllowScreen": self = .allowScreen
        case "AllowAutomation": self = .allowAutomation
        case "SeeWindow": self = .seeWindow(words: try it.field("words"))
        case "UseTool": self = .useTool(number: try it.field("number"))
        case "TakeBack": self = .takeBack(id: try it.field("id"))
        case "Replace": self = .replace(text: try it.field("text"))
        case "OpenPage": self = .openPage(address: try it.field("address"))
        case "Nothing": self = .nothing
        default: throw it.unknown
        }
    }
}

extension FfiHelperStep: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case let .`open`(id): try encoder.variant("Open") { try $0.put("id", id) }
        case .show: try encoder.plain("Show")
        case let .join(id): try encoder.variant("Join") { try $0.put("id", id) }
        case let .event(id): try encoder.variant("Event") { try $0.put("id", id) }
        case let .done(id): try encoder.variant("Done") { try $0.put("id", id) }
        case .undo: try encoder.plain("Undo")
        case let .unmake(id): try encoder.variant("Unmake") { try $0.put("id", id) }
        case let .unmakeEvent(id): try encoder.variant("UnmakeEvent") { try $0.put("id", id) }
        case let .stopTimer(id): try encoder.variant("StopTimer") { try $0.put("id", id) }
        case let .copy(text): try encoder.variant("Copy") { try $0.put("text", text) }
        case let .reveal(path): try encoder.variant("Reveal") { try $0.put("path", path) }
        case .settings: try encoder.plain("Settings")
        case .allowReminders: try encoder.plain("AllowReminders")
        case .allowScreen: try encoder.plain("AllowScreen")
        case .allowAutomation: try encoder.plain("AllowAutomation")
        case let .seeWindow(words): try encoder.variant("SeeWindow") { try $0.put("words", words) }
        case let .useTool(number): try encoder.variant("UseTool") { try $0.put("number", number) }
        case let .takeBack(id): try encoder.variant("TakeBack") { try $0.put("id", id) }
        case let .openPage(address): try encoder.variant("OpenPage") { try $0.put("address", address) }
        case let .replace(text): try encoder.variant("Replace") { try $0.put("text", text) }
        case .nothing: try encoder.plain("Nothing")
        }
    }
}

public enum FfiHistoryStatus: Hashable, Sendable {
    case delivered
    case notPasted(reason: FfiNotPastedReason)
    case cancelled
}

extension FfiHistoryStatus: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "delivered": self = .delivered
        case "notPasted": self = .notPasted(reason: try it.value())
        case "cancelled": self = .cancelled
        default: throw it.unknown
        }
    }
}

public enum FfiHotkeyArmState: String, Sendable, Encodable {
    case waitingForPermission = "waiting_for_permission"
    case armed
    case paused
    case suspended
    case failed
}

public enum FfiHotkeyState: Hashable, Sendable {
    case notStarted
    case active(tapKind: FfiHotkeyTapKind)
    case failed(reason: FfiFailureReason)
}

extension FfiHotkeyState: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder, tag: "state")
        switch it.name {
        case "not_started": self = .notStarted
        case "active": self = .active(tapKind: try it.field("tapKind"))
        case "failed": self = .failed(reason: try it.field("reason"))
        default: throw it.unknown
        }
    }
}

public enum FfiHotkeyTapKind: String, Sendable, Codable {
    case listenOnly = "listen_only"
    case active
}

public enum FfiLastDelivery: Hashable, Sendable {
    case pasted
    case clipboard(reason: FfiFailureReason?)
    case failed(reason: FfiFailureReason)
    case none
}

extension FfiLastDelivery: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder, tag: "kind")
        switch it.name {
        case "pasted": self = .pasted
        case "clipboard": self = .clipboard(reason: try it.maybe("reason"))
        case "failed": self = .failed(reason: try it.field("reason"))
        case "none": self = .none
        default: throw it.unknown
        }
    }
}

public enum FfiModeKind: Hashable, Sendable {
    case raw
    case clean
    case professional
    case custom(instructions: String)
    case casual
    case prompt
}

extension FfiModeKind: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Raw": self = .raw
        case "Clean": self = .clean
        case "Professional": self = .professional
        case "Custom": self = .custom(instructions: try it.field("instructions"))
        case "Casual": self = .casual
        case "Prompt": self = .prompt
        default: throw it.unknown
        }
    }
}

extension FfiModeKind: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .raw: try encoder.plain("Raw")
        case .clean: try encoder.plain("Clean")
        case .professional: try encoder.plain("Professional")
        case let .custom(instructions): try encoder.variant("Custom") { try $0.put("instructions", instructions) }
        case .casual: try encoder.plain("Casual")
        case .prompt: try encoder.plain("Prompt")
        }
    }
}

public enum FfiModePick: Hashable, Sendable {
    case auto
    case mode(id: String)
}

extension FfiModePick: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Auto": self = .auto
        case "Mode": self = .mode(id: try it.field("id"))
        default: throw it.unknown
        }
    }
}

extension FfiModePick: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .auto: try encoder.plain("Auto")
        case let .mode(id): try encoder.variant("Mode") { try $0.put("id", id) }
        }
    }
}

public enum FfiModelKind: String, Sendable, Codable {
    case speech = "Speech"
    case llm = "Llm"
    case speaker = "Speaker"
}

public enum FfiModelSource: Hashable, Sendable {
    case huggingFace(repo: String, revision: String, filename: String)
    case url(url: String)
    case localFile(path: String)
}

extension FfiModelSource: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "HuggingFace": self = .huggingFace(repo: try it.field("repo"), revision: try it.field("revision"), filename: try it.field("filename"))
        case "Url": self = .url(url: try it.field("url"))
        case "LocalFile": self = .localFile(path: try it.field("path"))
        default: throw it.unknown
        }
    }
}

extension FfiModelSource: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case let .huggingFace(repo, revision, filename): try encoder.variant("HuggingFace") { try $0.put("repo", repo); try $0.put("revision", revision); try $0.put("filename", filename) }
        case let .url(url): try encoder.variant("Url") { try $0.put("url", url) }
        case let .localFile(path): try encoder.variant("LocalFile") { try $0.put("path", path) }
        }
    }
}

public enum FfiModifier: String, Sendable, Codable {
    case control = "Control"
    case leftControl = "LeftControl"
    case rightControl = "RightControl"
    case option = "Option"
    case leftOption = "LeftOption"
    case rightOption = "RightOption"
    case shift = "Shift"
    case leftShift = "LeftShift"
    case rightShift = "RightShift"
    case command = "Command"
    case leftCommand = "LeftCommand"
    case rightCommand = "RightCommand"
    case fn = "Fn"
}

public enum FfiNoAnswer: String, Sendable, Codable {
    case off = "Off"
    case tooSlow = "TooSlow"
    case offline = "Offline"
    case failed = "Failed"
    /// A tool needed a click, and none came.
    case noClick = "NoClick"
}

public enum FfiNotPastedReason: String, Sendable, Codable {
    case deliveryFailed = "delivery_failed"
    case secureField = "secure_field"
}

public enum FfiPermissionKind: String, Sendable, Codable {
    case microphone = "Microphone"
    case accessibility = "Accessibility"
    case inputMonitoring = "InputMonitoring"
}

public enum FfiPermissionState: String, Sendable, Codable {
    case granted
    case denied
    case notDetermined = "not_determined"
}

public enum FfiPolishBackend: Hashable, Sendable {
    case rules
    case llm(providerId: String)
}

extension FfiPolishBackend: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Rules": self = .rules
        case "Llm": self = .llm(providerId: try it.value())
        default: throw it.unknown
        }
    }
}

extension FfiPolishBackend: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .rules: try encoder.plain("Rules")
        case let .llm(providerId): try encoder.value("Llm", providerId)
        }
    }
}

public enum FfiProviderKind: Hashable, Sendable {
    case localLlama(modelId: String)
    case openAiCompatible(baseUrl: String, model: String, keyRef: String?)
    case anthropic(model: String, keyRef: String)
    case gemini(model: String, keyRef: String)
    case chatGpt(model: String, keyRef: String)
}

extension FfiProviderKind: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "LocalLlama": self = .localLlama(modelId: try it.field("model"))
        case "OpenAiCompatible": self = .openAiCompatible(baseUrl: try it.field("baseUrl"), model: try it.field("model"), keyRef: try it.maybe("key"))
        case "Anthropic": self = .anthropic(model: try it.field("model"), keyRef: try it.field("key"))
        case "Gemini": self = .gemini(model: try it.field("model"), keyRef: try it.field("key"))
        case "ChatGpt": self = .chatGpt(model: try it.field("model"), keyRef: try it.field("key"))
        default: throw it.unknown
        }
    }
}

extension FfiProviderKind: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case let .localLlama(modelId): try encoder.variant("LocalLlama") { try $0.put("model", modelId) }
        case let .openAiCompatible(baseUrl, model, keyRef): try encoder.variant("OpenAiCompatible") { try $0.put("baseUrl", baseUrl); try $0.put("model", model); try $0.put("key", keyRef) }
        case let .anthropic(model, keyRef): try encoder.variant("Anthropic") { try $0.put("model", model); try $0.put("key", keyRef) }
        case let .gemini(model, keyRef): try encoder.variant("Gemini") { try $0.put("model", model); try $0.put("key", keyRef) }
        case let .chatGpt(model, keyRef): try encoder.variant("ChatGpt") { try $0.put("model", model); try $0.put("key", keyRef) }
        }
    }
}

public enum FfiProviderProtocol: String, Sendable, Codable {
    case openAiCompatible = "OpenAiCompatible"
    case anthropic = "Anthropic"
    case gemini = "Gemini"
    case chatGpt = "ChatGpt"
}

public enum FfiRecordingTrigger: String, Sendable, Codable {
    case hold = "Hold"
    case handsFree = "HandsFree"
}

public enum FfiSettingGroup: String, Sendable, Codable {
    case dictation
    case appStyles = "app_styles"
    case textInsertion = "text_insertion"
    case startupAndSound = "startup_and_sound"
    case updates
    case history
    case memory
    case helper
    case agenda
    case talk
}

public enum FfiSettingKind: Hashable, Sendable {
    case `switch`
    case choice(choices: [FfiSettingChoice])
    case number(min: UInt32, max: UInt32, unit: String, nullable: Bool, noneLabel: String?, automaticLabel: String?)
    case shortcut
    case platformList(source: FfiSettingListSource, nullable: Bool)
}

extension FfiSettingKind: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Switch": self = .switch
        case "Choice": self = .choice(choices: try it.field("0"))
        case "Number": self = .number(min: try it.field("min"), max: try it.field("max"), unit: try it.field("unit"), nullable: try it.field("nullable"), noneLabel: try it.maybe("noneLabel"), automaticLabel: try it.maybe("automaticLabel"))
        case "Shortcut": self = .shortcut
        case "PlatformList": self = .platformList(source: try it.field("source"), nullable: try it.field("nullable"))
        default: throw it.unknown
        }
    }
}

public enum FfiSettingListSource: String, Sendable, Codable {
    case microphones
    case speechModels = "speech_models"
    case languages
    case modes
    case services
}

public enum FfiSettingPlatform: String, Sendable, Codable {
    case macOs = "mac_os"
    case windows
    case linux
    case ios
}

public enum FfiSettingValue: Hashable, Sendable {
    case bool(value: Bool)
    case choice(value: String)
    case number(value: UInt32?)
    case shortcut(value: FfiHotkeyBinding)
    case listItem(value: String?)
}

extension FfiSettingValue: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Bool": self = .bool(value: try it.field("0"))
        case "Choice": self = .choice(value: try it.field("0"))
        case "Number": self = .number(value: try it.maybe("0"))
        case "Shortcut": self = .shortcut(value: try it.field("0"))
        case "ListItem": self = .listItem(value: try it.maybe("0"))
        default: throw it.unknown
        }
    }
}

extension FfiSettingValue: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case let .bool(value): try encoder.variant("Bool") { try $0.put("0", value) }
        case let .choice(value): try encoder.variant("Choice") { try $0.put("0", value) }
        case let .number(value): try encoder.variant("Number") { try $0.put("0", value) }
        case let .shortcut(value): try encoder.variant("Shortcut") { try $0.put("0", value) }
        case let .listItem(value): try encoder.variant("ListItem") { try $0.put("0", value) }
        }
    }
}

public enum FfiShotOf: String, Sendable, Codable {
    case window = "Window"
    case part = "Part"
    case screen = "Screen"
}

public enum FfiStyle: String, Sendable, Codable {
    case professional
    case casual
    case prompt
}

/// What came of the search with the user's key.
public enum FfiSearched: String, Hashable, Sendable, Codable {
    /// There was none, or the service searched by itself.
    case no = "No"
    case found = "Found"
    case badKey = "BadKey"
    case noCredit = "NoCredit"
    case failed = "Failed"
    /// The service searched by itself, and said so.
    case itself = "Itself"
    /// A tool of the user was asked.
    case tool = "Tool"
}

public enum FfiTalkDone: Hashable, Sendable {
    case reminded(id: String)
    case remindersRefused
    case reminderFailed
    case unmade(removed: Bool)
    case eventAdded(id: String)
    case eventRefused
    case eventFailed
    case eventRemoved(removed: Bool)
    case appFailed
    case appOpened
    /// After `FfiTalkOrder.openFile` and `openFolder`.
    case fileWent(FfiFileWent)
    case handled(FfiAppWent)
    case paneOpened(Bool)
    case displaySlept(Bool)
    case shotSaved(path: String)
    case shotCopied
    case shotCancelled
    case shotRefused
    case shotFailed
    /// `sources` are the addresses that the answer cites, as the service gave them. Only `FfiThreadsView.sources` may be shown.
    case answered(id: UInt64, answer: String, sources: [String] = [], searched: FfiSearched = .no, tool: String = "")
    case notAnswered(id: UInt64, why: FfiNoAnswer)
    /// Nil where the volume cannot be changed.
    case turned(before: FfiVolume?, now: FfiVolume?)
    case played(FfiPlayed)
    case arranged(FfiArranged)
    case looked(id: UInt64, found: FfiFound)
    case replaced(how: FfiReplaced)
    case reminderChanged(changed: Bool)
}

extension FfiTalkDone: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Reminded": self = .reminded(id: try it.field("id"))
        case "RemindersRefused": self = .remindersRefused
        case "ReminderFailed": self = .reminderFailed
        case "Unmade": self = .unmade(removed: try it.field("removed"))
        case "EventAdded": self = .eventAdded(id: try it.field("id"))
        case "EventRefused": self = .eventRefused
        case "EventFailed": self = .eventFailed
        case "EventRemoved": self = .eventRemoved(removed: try it.field("removed"))
        case "AppFailed": self = .appFailed
        case "AppOpened": self = .appOpened
        case "FileWent": self = .fileWent(try it.field("how"))
        case "Handled": self = .handled(try it.field("how"))
        case "PaneOpened": self = .paneOpened(try it.field("opened"))
        case "DisplaySlept": self = .displaySlept(try it.field("slept"))
        case "ShotSaved": self = .shotSaved(path: try it.field("path"))
        case "ShotCopied": self = .shotCopied
        case "ShotCancelled": self = .shotCancelled
        case "ShotRefused": self = .shotRefused
        case "ShotFailed": self = .shotFailed
        case "Answered": self = .answered(id: try it.field("id"), answer: try it.field("answer"), sources: try it.field("sources"), searched: try it.field("searched"), tool: try it.field("tool"))
        case "NotAnswered": self = .notAnswered(id: try it.field("id"), why: try it.field("why"))
        case "Turned": self = .turned(before: try it.maybe("before"), now: try it.maybe("now"))
        case "Played": self = .played(try it.field("0"))
        case "Arranged": self = .arranged(try it.field("0"))
        case "Looked": self = .looked(id: try it.field("id"), found: try it.field("found"))
        case "Replaced": self = .replaced(how: try it.field("how"))
        case "ReminderChanged": self = .reminderChanged(changed: try it.field("changed"))
        default: throw it.unknown
        }
    }
}

extension FfiTalkDone: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case let .reminded(id): try encoder.variant("Reminded") { try $0.put("id", id) }
        case .remindersRefused: try encoder.plain("RemindersRefused")
        case .reminderFailed: try encoder.plain("ReminderFailed")
        case let .unmade(removed): try encoder.variant("Unmade") { try $0.put("removed", removed) }
        case let .eventAdded(id): try encoder.variant("EventAdded") { try $0.put("id", id) }
        case .eventRefused: try encoder.plain("EventRefused")
        case .eventFailed: try encoder.plain("EventFailed")
        case let .eventRemoved(removed): try encoder.variant("EventRemoved") { try $0.put("removed", removed) }
        case .appFailed: try encoder.plain("AppFailed")
        case .appOpened: try encoder.plain("AppOpened")
        case .fileWent(let how): try encoder.variant("FileWent") { try $0.put("how", how) }
        case .handled(let how): try encoder.variant("Handled") { try $0.put("how", how) }
        case .paneOpened(let opened): try encoder.variant("PaneOpened") { try $0.put("opened", opened) }
        case .displaySlept(let slept): try encoder.variant("DisplaySlept") { try $0.put("slept", slept) }
        case let .shotSaved(path): try encoder.variant("ShotSaved") { try $0.put("path", path) }
        case .shotCopied: try encoder.plain("ShotCopied")
        case .shotCancelled: try encoder.plain("ShotCancelled")
        case .shotRefused: try encoder.plain("ShotRefused")
        case .shotFailed: try encoder.plain("ShotFailed")
        case let .answered(id, answer, sources, searched, tool): try encoder.variant("Answered") { try $0.put("id", id); try $0.put("answer", answer); try $0.put("sources", sources); try $0.put("searched", searched); try $0.put("tool", tool) }
        case let .notAnswered(id, why): try encoder.variant("NotAnswered") { try $0.put("id", id); try $0.put("why", why) }
        case let .turned(before, now): try encoder.variant("Turned") { try $0.put("before", before); try $0.put("now", now) }
        case .played(let it): try encoder.variant("Played") { try $0.put("0", it) }
        case .arranged(let it): try encoder.variant("Arranged") { try $0.put("0", it) }
        case let .looked(id, found): try encoder.variant("Looked") { try $0.put("id", id); try $0.put("found", found) }
        case let .replaced(how): try encoder.variant("Replaced") { try $0.put("how", how) }
        case let .reminderChanged(changed): try encoder.variant("ReminderChanged") { try $0.put("changed", changed) }
        }
    }
}

public enum FfiEvery: String, Hashable, Sendable, Codable {
    case day = "Day"
    case week = "Week"
    case month = "Month"
    case year = "Year"
}

/// The rhythm of a reminder, without an end.
public struct FfiRepeat: Hashable, Sendable, Codable {
    public var every: FfiEvery
    /// 2 for every other one.
    public var each: UInt64
    /// Of a week, from Sunday on, which is 0.
    public var days: [Int64]?
    public init(every: FfiEvery, each: UInt64 = 1, days: [Int64]? = nil) { (self.every, self.each, self.days) = (every, each, days) }
}

/// A reminder that is not done, also one without a day.
public struct FfiOpenReminder: Hashable, Sendable, Codable {
    public var id: String
    public var title: String
    public var due: UInt64?
    public var wholeDay: Bool
    public var repeats: Bool
    public init(id: String, title: String, due: UInt64?, wholeDay: Bool, repeats: Bool) {
        (self.id, self.title, self.due, self.wholeDay, self.repeats) = (id, title, due, wholeDay, repeats)
    }
}

/// What becomes of a reminder.
public enum FfiReminderTo: Hashable, Sendable {
    case done
    case due(at: UInt64, wholeDay: Bool)
    /// As it was before the last change.
    case before
}

extension FfiReminderTo: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Done": self = .done
        case "Due": self = .due(at: try it.field("at"), wholeDay: try it.field("wholeDay"))
        case "Before": self = .before
        default: throw it.unknown
        }
    }
}

/// What became of the new text.
public enum FfiReplaced: String, Hashable, Sendable, Codable {
    case yes = "Yes"
    case moved = "Moved"
    case `private` = "Private"
    case failed = "Failed"
}

/// The text that the user selected in the app in front.
public struct FfiSelection: Hashable, Sendable, Codable {
    public var place: String
    public var text: String
    public var isEditable: Bool
    public init(place: String, text: String, isEditable: Bool) { (self.place, self.text, self.isEditable) = (place, text, isEditable) }
}

public enum FfiSelected: Hashable, Sendable {
    case text(FfiSelection)
    case nothing
    case `private`
    case tooLong
}

extension FfiSelected: Codable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Text": self = .text(try it.field("0"))
        case "Nothing": self = .nothing
        case "Private": self = .private
        case "TooLong": self = .tooLong
        default: throw it.unknown
        }
    }

    public func encode(to encoder: Encoder) throws {
        switch self {
        case .text(let it): try encoder.variant("Text") { try $0.put("0", it) }
        case .nothing: try encoder.plain("Nothing")
        case .private: try encoder.plain("Private")
        case .tooLong: try encoder.plain("TooLong")
        }
    }
}

public enum FfiTalkOrder: Hashable, Sendable {
    case nothing
    case shot(of: FfiShotOf, copies: Bool)
    case remind(title: String, due: UInt64, wholeDay: Bool, repeats: FfiRepeat?)
    /// All that are not done, for `FfiHelperDesk.pickReminder`. `asks`: macOS may ask the user for the permission.
    case findReminders(asks: Bool)
    case changeReminder(id: String, to: FfiReminderTo)
    case unmake(id: String)
    case addEvent(title: String, start: UInt64, end: UInt64, wholeDay: Bool)
    case removeEvent(id: String)
    case findApp
    case openApp(path: String)
    case openPage(address: String)
    case `open`(id: String)
    case handOver(page: String, words: String)
    /// `search` is there only when the web may be searched for it.
    case ask(id: UInt64, system: String, user: String, search: FfiQuestionSearch?, window: Bool)
    case turn(FfiTurn)
    case play(FfiPlay)
    /// For Spotify without a link, `FfiHelperDesk.findTrack` comes first.
    case playSong(FfiSong)
    /// Without `app` the window in front. `app` can be a path. `waits`: it was just opened, and its window may still come.
    case arrange(to: FfiWindowPlace, app: String, waits: Bool = false)
    /// Asks Spotlight, and `FfiHelperDesk.pickFile` gets what it finds.
    case findFiles(FfiFileSearch)
    /// One of those that were found. `shows`: in the Finder, and it is not opened.
    case openFile(path: String, shows: Bool)
    case openFolder(FfiFolder)
    /// The apps that run, without Onset, for `FfiHelperDesk.pickRunning`.
    case findRunning
    /// Some of those that were listed.
    case handle(FfiAppDo, paths: [String])
    /// Of System Settings.
    case openPane(page: String)
    case sleepDisplay
    /// For `Engine.look`, and its `id` comes back with what was found.
    case look(id: UInt64, of: FfiLook)
    /// For `FfiEngine.selection`, and `FfiHelperDesk.takeSelection` gets what it finds.
    case readSelection
    /// For `FfiEngine.replaceSelection`. Only a click gives it.
    case replace(place: String, old: String, text: String)
}

extension FfiTalkOrder: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Nothing": self = .nothing
        case "Shot": self = .shot(of: try it.field("of"), copies: try it.field("copies"))
        case "Remind": self = .remind(title: try it.field("title"), due: try it.field("due"), wholeDay: try it.field("wholeDay"), repeats: try it.maybe("repeats"))
        case "Unmake": self = .unmake(id: try it.field("id"))
        case "AddEvent": self = .addEvent(title: try it.field("title"), start: try it.field("start"), end: try it.field("end"), wholeDay: try it.field("wholeDay"))
        case "RemoveEvent": self = .removeEvent(id: try it.field("id"))
        case "FindReminders": self = .findReminders(asks: try it.field("asks"))
        case "ChangeReminder": self = .changeReminder(id: try it.field("id"), to: try it.field("to"))
        case "FindApp": self = .findApp
        case "OpenApp": self = .openApp(path: try it.field("path"))
        case "OpenPage": self = .openPage(address: try it.field("address"))
        case "Open": self = .`open`(id: try it.field("id"))
        case "HandOver": self = .handOver(page: try it.field("page"), words: try it.field("words"))
        case "Ask": self = .ask(id: try it.field("id"), system: try it.field("system"), user: try it.field("user"), search: try it.maybe("search"), window: try it.field("window"))
        case "Turn": self = .turn(try it.field("0"))
        case "Play": self = .play(try it.field("0"))
        case "PlaySong": self = .playSong(try it.field("0"))
        case "Arrange": self = .arrange(to: try it.field("to"), app: try it.maybe("app") ?? "", waits: try it.maybe("waits") ?? false)
        case "FindFiles": self = .findFiles(try it.field("0"))
        case "OpenFile": self = .openFile(path: try it.field("path"), shows: try it.field("shows"))
        case "OpenFolder": self = .openFolder(try it.field("place"))
        case "FindRunning": self = .findRunning
        case "Handle": self = .handle(try it.field("does"), paths: try it.field("paths"))
        case "OpenPane": self = .openPane(page: try it.field("page"))
        case "SleepDisplay": self = .sleepDisplay
        case "Look": self = .look(id: try it.field("id"), of: try it.field("of"))
        case "ReadSelection": self = .readSelection
        case "Replace": self = .replace(place: try it.field("place"), old: try it.field("old"), text: try it.field("text"))
        default: throw it.unknown
        }
    }
}

public enum FfiUpdateChannel: String, Sendable, Codable {
    case stable
    case nightly
}

public enum FfiUpdateCheckOutcome: Hashable, Sendable {
    case upToDate
    case noAssetForPlatform(version: String, build: UInt64, notesUrl: String)
    case unsupportedSchema(schema: UInt32, releasesUrl: String)
    case available(update: FfiAvailableUpdate)
}

extension FfiUpdateCheckOutcome: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "UpToDate": self = .upToDate
        case "NoAssetForPlatform": self = .noAssetForPlatform(version: try it.field("version"), build: try it.field("build"), notesUrl: try it.field("notesUrl"))
        case "UnsupportedSchema": self = .unsupportedSchema(schema: try it.field("schema"), releasesUrl: try it.field("releasesUrl"))
        case "Available": self = .available(update: try it.field("0"))
        default: throw it.unknown
        }
    }
}

public enum FfiUpdateLine: Hashable, Sendable {
    case checkWaits
    case checking
    case upToDate
    case downloading(version: String)
    case ready(version: String)
    case installWaits(version: String)
    case installing(version: String)
    case newerFormat
    case checkFailed(reason: String)
    case downloadFailed(reason: String)
    case installFailed(reason: String)
    case replaceByHand
    case reopen
    case done(version: String)
}

extension FfiUpdateLine: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .checkWaits: try encoder.plain("CheckWaits")
        case .checking: try encoder.plain("Checking")
        case .upToDate: try encoder.plain("UpToDate")
        case let .downloading(version): try encoder.variant("Downloading") { try $0.put("version", version) }
        case let .ready(version): try encoder.variant("Ready") { try $0.put("version", version) }
        case let .installWaits(version): try encoder.variant("InstallWaits") { try $0.put("version", version) }
        case let .installing(version): try encoder.variant("Installing") { try $0.put("version", version) }
        case .newerFormat: try encoder.plain("NewerFormat")
        case let .checkFailed(reason): try encoder.variant("CheckFailed") { try $0.put("reason", reason) }
        case let .downloadFailed(reason): try encoder.variant("DownloadFailed") { try $0.put("reason", reason) }
        case let .installFailed(reason): try encoder.variant("InstallFailed") { try $0.put("reason", reason) }
        case .replaceByHand: try encoder.plain("ReplaceByHand")
        case .reopen: try encoder.plain("Reopen")
        case let .done(version): try encoder.variant("Done") { try $0.put("version", version) }
        }
    }
}

public enum FfiUpdateStep: String, Sendable, Encodable {
    case waiting = "Waiting"
    case checking = "Checking"
    case upToDate = "UpToDate"
    case checkFailed = "CheckFailed"
    case newerFormat = "NewerFormat"
    case downloading = "Downloading"
    case downloadFailed = "DownloadFailed"
    case ready = "Ready"
    case installing = "Installing"
    case refused = "Refused"
    case installFailed = "InstallFailed"
    case installed = "Installed"
    case done = "Done"
}

public enum FfiVocabSource: String, Sendable, Codable {
    case manual = "Manual"
    case learned = "Learned"
}

public enum FfiError: Swift.Error, Hashable, LocalizedError {
    case Permission(kind: FfiPermissionKind)
    case NoModel
    case Audio(message: String)
    case Stt(message: String)
    case Llm(message: String)
    case Deliver(message: String)
    case Io(message: String)
    case Network(message: String)
    case NotImplemented(message: String)
    /// A call trapped in the engine. The engine goes on.
    case Internal(message: String)

    public var errorDescription: String? { String(reflecting: self) }
}

extension FfiError: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Permission": self = .Permission(kind: try it.value())
        case "NoModel": self = .NoModel
        case "Audio": self = .Audio(message: try it.value())
        case "Stt": self = .Stt(message: try it.value())
        case "Llm": self = .Llm(message: try it.value())
        case "Deliver": self = .Deliver(message: try it.value())
        case "Io": self = .Io(message: try it.value())
        case "Network": self = .Network(message: try it.value())
        case "NotImplemented": self = .NotImplemented(message: try it.value())
        default: throw it.unknown
        }
    }
}
