// The Swift side of blood/ffi/mac.blood, with the names and shapes that UniFFI makes for the Rust engine
// (crates/inflect-ffi), so that the app cannot tell the two engines apart. scripts/build-apple.sh copies this folder into
// Sources/InflectCore when ONSET_ENGINE is blood.
//
// Every call has a name, takes one value as JSON and gives one back. A trap in Blood ends the call and not the app. A call
// that can throw then throws `FfiError.Internal`, and every other one has an answer here that does no harm.
import CryptoKit
import Foundation
import InflectCoreFFI
import os

/// What the engine tells. It comes from threads of the engine, one call at a time.
public protocol FfiEngineObserver: AnyObject, Sendable {
    func onStatusChanged(status: FfiEngineStatus)
    func onAudioLevel(level: FfiAudioLevel)
    func onPartialText(text: String)
    func onDictationFinished(entry: FfiHistoryEntry)
    /// A dictation that was not pasted (see `entry.status`) was saved to History.
    func onDictationSaved(entry: FfiHistoryEntry)
    /// A dictation was not pasted and is not in History: `entry` has the last copy of its words.
    func onDictationUnsaved(entry: FfiHistoryEntry)
    /// See `EngineObserver` in blood/core/ports.blood: what is said now is for Onset, what was said, and Escape at rest.
    func onTalkStarted()
    func onTalk(words: String)
    /// The microphone stays on from the one to the other, and `onTalk` comes for each thing the user says.
    func onChatStarted()
    func onChatEnded(answersTheRest: Bool)
    func onEscape()
    /// The style of the dictation under way is known. Once per dictation while app styles are
    /// on, shortly after the key goes down.
    func onStyleChosen(choice: FfiStyleChoice)
    /// Somebody corrected a name in the text Onset had just pasted, and Onset spells it that way
    /// from now on. Never sent while a dictation runs.
    func onWordLearned(word: FfiLearnedWord)
    func onDownloadProgress(progress: FfiDownloadProgress)
    func onError(error: FfiError)
}

/// Gets the answer to a question while it comes, for `FfiHelperDesk.talkPart`.
public protocol FfiAnswerParts: AnyObject, Sendable {
    /// All of it so far, at most 20 times a second. Empty when the service starts to search the web.
    func onPart(text: String)
    /// A tool may change something, so the user has to click first. For `FfiHelperDesk.toolAsks`.
    func onOffer(offer: FfiToolOffer)
}

public extension FfiAnswerParts {
    func onOffer(offer: FfiToolOffer) {}
}

/// The engine of the app.
public final class InflectHandle: Sendable {
    /// What Blood knows the engine by.
    private let number: UInt64
    private let shell: Shell
    private let known: OSAllocatedUnfairLock<FfiSettings>

    /// `dataDir` or the usual folder.
    public init(dataDir: String?) throws {
        let shell = Shell()
        self.shell = shell
        // The engine calls until it has ended, so it has a share of its own.
        let context = Unmanaged.passRetained(shell)
        do {
            let folder = try written(dataDir)
            number = try result("open") { reply in
                lend(folder) { folder, length in
                    var calls = onset_ffi_mac_app_Shell(context: context.toOpaque(), level: levelCame, told: newsCame)
                    return onset_mac_open(folder, length, &calls, reply)
                }
            }
        } catch {
            context.release()
            throw error
        }
        do {
            let first: SettingsOnTheWire = try engine(number, "settings", true)
            known = OSAllocatedUnfairLock(initialState: first.whole)
        } catch {
            // An app without the user's settings would save others over them.
            end(number, shell)
            throw error
        }
    }

    deinit { end(number, shell) }

    private func ask<Value: Decodable>(_ call: String) throws -> Value { try ask(call, true) }

    private func ask<Value: Decodable>(_ call: String, _ input: some Encodable) throws -> Value { try engine(number, call, input) }

    private func order(_ call: String) throws { let _: Done = try ask(call) }

    private func order(_ call: String, _ input: some Encodable) throws { let _: Done = try ask(call, input) }

    /// Every permission and the status from one read. The system is asked once for each
    /// permission, which `checkPermission` for each and then `status` does many times over.
    /// `nil` when the engine has shut down.
    public func access() -> FfiAccess? { (try? ask("access") as FfiAccess?) ?? nil }

    /// Asks the service that may answer questions, and answers for `FfiHelperDesk.talkDone`.
    /// Takes seconds, and ends as soon as `desk` does not wait for it any more. `parts` hears of it on this thread.
    /// With `search` the service may search the web, where it can.
    public func answer(id: UInt64, system: String, user: String, search: FfiQuestionSearch? = nil, window: Bool, desk: FfiHelperDesk, parts: FfiAnswerParts) -> FfiTalkDone {
        let question: Fields = ["id": id, "desk": desk.number, "system": system, "user": user, "search": search, "window": window]
        return (try? engine(number, "answer", question) { json in
            guard let part = try? JSONDecoder().decode(AnswerPart.self, from: Data(json.utf8)) else { return }
            switch part {
            case .text(let text): parts.onPart(text: text)
            case .asks(let offer): parts.onOffer(offer: offer)
            }
        }) ?? .notAnswered(id: id, why: .failed)
    }

    /// Lets the call go out that the card with this number shows, once. Only after `FfiHelperDesk.allowTool` said yes.
    public func allowTool(number: UInt64) { let _: Bool? = try? ask("allow_tool", number) }

    /// Fetches what a card shows, and answers for `FfiHelperDesk.talkDone`. Ends as `answer` does.
    public func look(id: UInt64, of: FfiLook, fahrenheit: Bool, desk: FfiHelperDesk) -> FfiTalkDone {
        let look: Fields = ["id": id, "desk": desk.number, "of": of, "fahrenheit": fahrenheit]
        return .looked(id: id, found: (try? ask("look", look)) ?? .failed(.failed))
    }

    /// What is selected in the app in front, as far as the user lets Buddy see it. Takes up to a second.
    public func selection() -> FfiSelected { (try? ask("selection")) ?? .nothing }

    /// Puts `text` in place of `old`, if that is still selected at this place. Takes up to a second.
    public func replaceSelection(place: String, old: String, text: String) -> FfiReplaced {
        (try? ask("replace_selection", ["place": place, "old": old, "text": text] as Fields)) ?? .failed
    }

    /// The bytes of a picture that `look` found. Nil when it does not come.
    public func picture(id: UInt64, image: String, desk: FfiHelperDesk) -> Data? {
        let picture: Fields = ["id": id, "desk": desk.number, "image": image]
        return (try? ask("picture", picture) as String).flatMap { Data(base64Encoded: $0) }.flatMap { $0.isEmpty ? nil : $0 }
    }

    /// Another app came to the front: the next words go there, and so do the ones being spoken.
    /// Returns at once. The engine reads the app itself when a dictation needs it.
    public func appInFront(bundleId: String?, name: String) {
        try? order("app_in_front", ["bundle_id": bundleId, "name": name] as Fields)
    }

    /// A text field of Onset's own panel has the keyboard, with this before the cursor, or nil when it is elsewhere. The
    /// panel takes it without coming to the front, so nobody else can tell the engine.
    public func ownField(beforeCursor: String?) { let _: Bool? = try? ask("own_field", beforeCursor) }

    /// See `Engine.chat_goes_on` in blood/engine/runtime/front.blood. Returns at once.
    public func chatGoesOn() { try? order("chat_goes_on") }

    /// The mode Auto uses, or would use, in the app in front. Can take half a second in a browser.
    public func autoHere() throws -> FfiStyleChoice { try ask("auto_here") }

    public func beginDictation(trigger: FfiRecordingTrigger) throws { try order("begin_dictation", trigger) }

    public func cancelChatgptSignIn() throws { try order("cancel_chatgpt_sign_in") }

    public func cancelDictation() throws { try order("cancel_dictation") }

    public func cancelModelDownload(id: String) throws -> Bool { try ask("cancel_model_download", id) }

    public func catalogModels() throws -> [FfiModelSpec] { try ask("catalog_models") }

    /// The first call reads the Keychain. Call these four away from the main thread.
    public func chatgptStatus() throws -> FfiChatGptStatus { try ask("chatgpt_status") }

    public func checkPermission(kind: FfiPermissionKind) -> FfiPermissionState {
        (try? ask("check_permission", kind)) ?? .notDetermined
    }

    public func clearHistory() throws { try order("clear_history") }

    public func createMode(mode: FfiMode) throws -> FfiMode { try ask("create_mode", mode) }

    public func createProvider(config: FfiProviderConfig) throws -> FfiProviderConfig { try ask("create_provider", config) }

    public func createVocab(entry: FfiVocabEntry) throws -> FfiVocabEntry { try ask("create_vocab", entry) }

    public func deleteHistoryEntry(id: String) throws -> Bool { try ask("delete_history_entry", id) }

    public func deleteMode(id: String) throws { try order("delete_mode", id) }

    public func deleteModel(id: String) throws { try order("delete_model", id) }

    public func deleteProvider(id: String) throws { try order("delete_provider", id) }

    public func deleteVocab(id: String) throws -> Bool { try ask("delete_vocab", id) }

    /// The model as it would be installed. `kind` counts when the file does not say what it is.
    public func describeHuggingfaceCandidate(candidate: FfiHuggingFaceCandidate, kind: FfiModelKind) throws -> FfiModelSpec {
        try ask("describe_huggingface_candidate", ["candidate": candidate, "kind": kind] as Fields)
    }

    public func diagnostics() -> FfiDiagnosticsSnapshot {
        (try? ask("diagnostics"))
            ?? FfiDiagnosticsSnapshot(
                process: .app, microphone: .notDetermined, accessibilityTrusted: false, listenEventAccess: false,
                postEventAccess: false, secureKeyboardInput: false, hotkey: .notStarted, tapReceivedEvent: false,
                tapReenableCount: 0, speechModel: nil, speechModelLoaded: false, lastDictation: nil)
    }

    public func diagnosticsJson() throws -> String { try ask("diagnostics_json") }

    /// `false` when OpenAI did not confirm that the sign-in has ended there.
    public func disconnectChatgpt() throws -> Bool { try ask("disconnect_chatgpt") }

    public func endDictation() throws { try order("end_dictation") }

    public func ensureHotkeyActive() throws { try order("ensure_hotkey_active") }

    public func getSetting(id: String) throws -> FfiSettingValue { try ask("get_setting", id) }

    public func historyEntry(id: String) throws -> FfiHistoryEntry? { try ask("history_entry", id) }

    public func importLocalModel(path: String, kind: FfiModelKind?) throws -> FfiInstalledModel {
        try ask("import_local_model", ["path": path, "kind": kind] as Fields)
    }

    public func installedModels() throws -> [FfiInstalledModel] { try ask("installed_models") }

    public func learnFromCorrection(historyId: String, editedText: String) throws -> FfiVocabEntry? {
        try ask("learn_from_correction", ["id": historyId, "edited": editedText] as Fields)
    }

    public func listMicrophones() throws -> [FfiAudioDevice] { try ask("list_microphones") }

    public func listModels() throws -> FfiModelList { try ask("list_models") }

    public func listModes() -> [FfiMode] { (try? ask("list_modes")) ?? [] }

    public func listVocab() throws -> [FfiVocabEntry] { try ask("list_vocab") }

    public func logHotkeyArmState(state: FfiHotkeyArmState, reason: String?) {
        try? order("log_hotkey_arm_state", ["state": state, "reason": reason] as Fields)
    }

    /// `reason` is what `FfiHelperDesk.takeTrouble` said.
    public func logBuddy(reason: String) { try? order("log_buddy", reason) }

    public func logUpdate(step: FfiUpdateStep, version: String?, reason: String?) {
        try? order("log_update", ["step": step, "version": version, "reason": reason] as Fields)
    }

    public func lookupHuggingfaceModel(urlOrRef: String) throws -> FfiHuggingFaceRepo {
        try ask("lookup_huggingface_model", urlOrRef)
    }

    public func modelDiskUsage() throws -> FfiDiskUsage { try ask("model_disk_usage") }

    public func openPermissionSettings(kind: FfiPermissionKind) throws { try order("open_permission_settings", kind) }

    public func polishText(text: String, modeId: String?) throws -> FfiPolishRun {
        try ask("polish_text", ["text": text, "mode": modeId] as Fields)
    }

    public func queryHistory(query: FfiHistoryQuery) throws -> [FfiHistoryEntry] { try ask("query_history", query) }

    public func requestPermission(kind: FfiPermissionKind) throws -> FfiPermissionState { try ask("request_permission", kind) }

    public func searchHuggingfaceModels(query: String, limit: UInt32) throws -> [FfiHuggingFaceSearchResult] {
        try ask("search_huggingface_models", ["query": query, "limit": limit] as Fields)
    }

    public func selectModel(id: String) throws { try order("select_model", id) }

    public func setObserver(observer: FfiEngineObserver?) {
        if observer != nil { shell.set(observer) }
        try? order("set_observer", observer != nil)
        if observer == nil { shell.set(nil) }
    }

    public func setProviderApiKey(keyRef: String, secret: String) throws {
        try order("set_provider_api_key", ["key": keyRef, "secret": secret] as Fields)
    }

    public func setSetting(id: String, value: FfiSettingValue) throws {
        try order("set_setting", ["id": id, "value": value] as Fields)
    }

    /// When the engine cannot say, these are the last ones it said. The app changes one of them and saves them all, so
    /// the defaults in their place would cost the user the others.
    public func settings() -> FfiSettings {
        guard let now: SettingsOnTheWire = try? ask("settings") else { return known.withLock { $0 } }
        let settings = now.whole
        known.withLock { $0 = settings }
        return settings
    }

    public func shutdown() throws { try order("shutdown") }

    public func start() throws { try order("start") }

    /// The page to open in the browser. It can hold a token that names the account: open it, and
    /// neither show nor log it.
    public func startChatgptSignIn(anotherAccount: Bool) throws -> String { try ask("start_chatgpt_sign_in", anotherAccount) }

    public func startModelSpecDownload(spec: FfiModelSpec) throws { try order("start_model_spec_download", spec) }

    public func status() -> FfiEngineStatus { (try? ask("status")) ?? .noModel }

    public func stop() throws { try order("stop") }

    /// Turns the shortcut off, as `stop` does, but only when no dictation is in progress and none
    /// still waits to be transcribed or saved. Returns whether it did. After `true` the app can be
    /// closed without losing words.
    public func stopIfNothingWaits() throws -> Bool { try ask("stop_if_nothing_waits") }

    /// Connects the web search for questions, or gives it another key.
    public func connectSearch(key: String) throws { try order("connect_search", key) }

    public func disconnectSearch() throws { try order("disconnect_search") }

    public func testSearch() throws -> FfiConnectionVerdict { try ask("test_search") }

    /// The connected servers with tools.
    public func tools() throws -> [FfiToolServer] { try ask("tools") }

    /// Asks a server for its tools and keeps nothing. Can take a minute, because a command may load its program first.
    public func lookAtTool(new: FfiNewTool) throws -> FfiToolLook { try ask("look_at_tool", new) }

    /// Connects it with those of its tools that Buddy may use. The key goes to the Keychain. Gives its id.
    public func addTool(new: FfiNewTool, allowed: [String]) throws -> String { try ask("add_tool", ["new": new, "allowed": allowed] as Fields) }

    public func changeTool(id: String, isOn: Bool, allowed: [String]) throws { try order("change_tool", ["id": id, "is_on": isOn, "allowed": allowed] as Fields) }

    /// Its key goes too.
    public func removeTool(id: String) throws { try order("remove_tool", id) }

    /// Asks a connected server for its tools.
    public func testTool(id: String) throws -> FfiToolLook { try ask("test_tool", id) }

    public func testProvider(id: String) throws -> FfiConnectionVerdict { try ask("test_provider", id) }

    /// Takes back exactly what `onWordLearned` told. Returns whether it was still there.
    public func undoLearned(word: FfiLearnedWord) throws -> Bool { try ask("undo_learned", word) }

    public func updateMode(mode: FfiMode) throws -> FfiMode { try ask("update_mode", mode) }

    public func updateProvider(config: FfiProviderConfig) throws -> FfiProviderConfig { try ask("update_provider", config) }

    public func updateSettings(settings: FfiSettings) throws { try order("update_settings", SettingsOnTheWire(settings)) }

    public func updateVocab(entry: FfiVocabEntry) throws -> FfiVocabEntry { try ask("update_vocab", entry) }
}

/// See `Desk` in blood/engine/helper.blood. Every `now` is in milliseconds since 1970.
public final class FfiHelperDesk: Sendable {
    /// 0 is none, and then every answer is the one of a desk without a machine.
    fileprivate let number: UInt64

    public init(servers: [FfiHelperServer], told: [FfiHelperTold]) {
        let start = (try? written(["servers": servers, "told": told] as Fields)) ?? Data()
        number = lend(start) { start, length in checked("desk") { onset_mac_desk_new(start, length) } } ?? 0
    }

    deinit { if number != 0 { _ = checked("desk") { onset_mac_desk_end(number) } } }

    private func call<Value>(_ call: String, _ input: some Encodable, _ read: (Data) throws -> Value) throws -> Value {
        let input = try written(input)
        return try read(answered(call) { reply in
            lend(Data(call.utf8)) { name, nameLength in
                lend(input) { onset_mac_desk(number, name, nameLength, $0, $1, reply) }
            }
        })
    }

    private func ask<Value: Decodable>(_ call: String, _ input: some Encodable = true) throws -> Value {
        try self.call(call, input) { try InflectCore.read($0) }
    }

    /// Bytes for the helper.
    private func frame(_ call: String, _ input: some Encodable = true) throws -> Data { try self.call(call, input) { $0 } }

    private func order(_ call: String, _ input: some Encodable = true) throws { let _: Done = try ask(call, input) }

    public func agendaLink(id: String, joins: Bool) -> FfiAgendaLink? {
        (try? ask("agenda_link", ["id": id, "joins": joins] as Fields) as FfiAgendaLink?) ?? nil
    }

    public func clearAgenda() { try? order("clear_agenda") }

    public func connect(address: String) -> Data { (try? frame("connect", address)) ?? Data() }

    /// Reads how Claude Code and Codex stand, and gives bytes for the helper. `program` is `onset-helper` in the app.
    public func lookAtAgents(program: String) -> Data { (try? frame("look_at_agents", ["program": program])) ?? Data() }

    /// Puts Onset's hooks into the settings of an agent, or takes them out. Bytes for the helper.
    public func connectAgent(id: String, program: String) -> Data {
        (try? frame("connect_agent", ["id": id, "program": program])) ?? Data()
    }

    public func disconnectAgent(id: String, program: String) -> Data {
        (try? frame("disconnect_agent", ["id": id, "program": program])) ?? Data()
    }

    /// Reads how Claude Code and Codex stand as apps that use Buddy, and opens or closes the door for all of them. `on` is
    /// the switch of the user. Bytes for the helper, as from the next two.
    public func lookAtGuests(program: String, on: Bool, now: UInt64) -> Data { guests("look_at_guests", nil, program, on, now) }

    /// Puts Buddy into the settings of an agent, or takes him out.
    public func connectGuest(id: String, program: String, on: Bool, now: UInt64) -> Data { guests("connect_guest", id, program, on, now) }
    public func disconnectGuest(id: String, program: String, on: Bool, now: UInt64) -> Data { guests("disconnect_guest", id, program, on, now) }

    private func guests(_ call: String, _ id: String?, _ program: String, _ on: Bool, _ now: UInt64) -> Data {
        (try? frame(call, ["id": id, "program": program, "on": on, "now": now] as Fields)) ?? Data()
    }

    /// Their rows on the Buddy page, and the settings for any other app.
    public func guests(around: FfiConnectionsAround) -> FfiGuestsView { (try? ask("guests", around)) ?? FfiGuestsView(rows: [], settings: "") }

    /// Does what other apps called for since `FfiHelperOrders.calls`. Answers with the reminders to add, and then wants to
    /// hear of each one.
    public func takeCalls(choice: FfiHelperSettings, zone: FfiAgendaZone, now: UInt64) -> [FfiGuestReminder] {
        (try? ask("take_calls", ["choice": choice, "zone": zone, "now": now] as Fields)) ?? []
    }

    /// `id` is nil when it is not there, because macOS or the user does not let Onset add any (`refused`), or for another reason.
    public func reminderAdded(_ reminder: FfiGuestReminder, id: String?, refused: Bool, now: UInt64) {
        try? order("reminder_added", ["number": reminder.number, "id": id, "why": refused ? "refused" : "failed", "now": now] as Fields)
    }

    /// The next words come from a field of Buddy's own card, and are no answer to another app.
    public func typed() { try? order("typed", true) }

    /// The file with the talks that were kept, when there is one.
    public func keptTalks() -> String? { (try? ask("kept_talks") as String?) ?? nil }

    public func clearTalks() throws { try order("clear_talks") }

    /// Where a session of an agent is open.
    public func place(id: String) -> FfiAgentPlace? { (try? ask("place", id) as FfiAgentPlace?) ?? nil }

    /// See `Desk.connections` in blood/engine/helper/connections.blood.
    public func connections(around: FfiConnectionsAround) -> [FfiConnection] { (try? ask("connections", around)) ?? [] }

    public func disconnect(server: String) -> Data { (try? frame("disconnect", server)) ?? Data() }

    public func ended() { try? order("ended") }

    public func escape() -> Bool { (try? ask("escape")) ?? false }

    public func isNeeded() -> Bool { (try? ask("is_needed")) ?? false }

    public func known() -> [FfiHelperServer] { (try? ask("known")) ?? [] }

    public func later(now: UInt64) { try? order("later", now) }

    public func link(id: String) -> FfiHelperLink? { (try? ask("link", id) as FfiHelperLink?) ?? nil }

    public func opened() { try? order("opened") }

    /// Bytes for the helper since the last call.
    public func outgoing() -> Data { (try? frame("outgoing")) ?? Data() }

    /// Call it after `view`.
    public func threads(now: UInt64) -> FfiThreadsView {
        (try? ask("threads", now)) ?? FfiThreadsView(card: nil, writing: [], answerable: [], answer: "", ask: nil, again: "")
    }

    public func pickThread(id: String, now: UInt64) -> Bool { (try? ask("pick_thread", ["id": id, "now": now] as Fields)) ?? false }

    /// The user wants to type an answer to a thread that waits.
    public func answerThread(id: String, now: UInt64) -> Bool { (try? ask("answer_thread", ["id": id, "now": now] as Fields)) ?? false }

    /// Only for a click on Send, with the text that stands on the card.
    public func sendDraft(number: UInt64, text: String, now: UInt64) -> Bool {
        (try? ask("send_draft", ["number": number, "text": text, "now": now] as Fields)) ?? false
    }

    public func cancelDraft() { try? order("cancel_draft") }

    /// What stands in the field of the draft with this number now.
    public func draftWritten(number: UInt64, text: String) { try? order("draft_written", ["number": number, "text": text] as Fields) }

    /// The close button of the card.
    public func dismissed(now: UInt64) { try? order("dismissed", now) }

    public func allowWriting(server: String) { try? order("allow_writing", server) }

    public func pointed(over: Bool, now: UInt64) { try? order("pointed", ["over": over, "now": now] as Fields) }

    /// How the user holds the card: with its pin, or with words that they typed into its field.
    public func held(pinned: Bool, words: Bool) { try? order("held", ["pinned": pinned, "words": words]) }

    /// Call it after `view`. `sounds` is the setting of the user.
    public func timers(sounds: Bool, now: UInt64) -> FfiTimersView {
        (try? ask("timers", ["sounds": sounds, "now": now] as Fields)) ?? FfiTimersView(rings: false, isRunning: false, keepsAwake: false, save: nil)
    }

    /// Those of the settings, at the start.
    public func restoreTimers(timers: [FfiHelperTimer]) { try? order("restore_timers", timers) }

    /// The installed apps, after `FfiTalkOrder.findApp`.
    public func pickApp(apps: [FfiApp], now: UInt64) -> FfiTalkOrder { (try? ask("pick_app", ["apps": apps, "now": now] as Fields)) ?? .nothing }

    /// After `FfiTalkOrder.findFiles`. Only one of these may be opened.
    public func pickFile(files: [FfiFile], now: UInt64) -> FfiTalkOrder { (try? ask("pick_file", ["files": files, "now": now] as Fields)) ?? .nothing }

    /// After `FfiTalkOrder.findRunning`.
    public func pickRunning(apps: [FfiRunning], now: UInt64) -> FfiTalkOrder { (try? ask("pick_running", ["apps": apps, "now": now] as Fields)) ?? .nothing }

    /// The user clicked a row of `FfiShownFiles`. `shows`: the sign beside it, for the Finder.
    public func pickRow(id: UInt64, shows: Bool) -> FfiTalkOrder { (try? ask("pick_row", ["id": id, "shows": shows] as Fields)) ?? .nothing }

    /// After `FfiTalkOrder.playSong`, when Spotify is to play it and has no link.
    public func findTrack(now: UInt64) -> FfiTalkOrder { (try? ask("find_track", now)) ?? .nothing }

    /// Why a question got no answer, once, for the log.
    public func takeTrouble() -> String? { (try? ask("take_trouble") as String?) ?? nil }

    /// After `FfiTalkOrder.readSelection`.
    public func takeSelection(found: FfiSelected, now: UInt64) -> FfiTalkOrder { (try? ask("take_selection", ["found": found, "now": now] as Fields)) ?? .nothing }

    /// After `FfiTalkOrder.findReminders`.
    public func pickReminder(reminders: [FfiOpenReminder], now: UInt64) -> FfiTalkOrder {
        (try? ask("pick_reminder", ["reminders": reminders, "now": now] as Fields)) ?? .nothing
    }

    /// The brief of the morning, when `FfiThreadsView.brief` says so.
    public func brief(zone: FfiAgendaZone, now: UInt64) -> FfiTalkOrder { (try? ask("brief", ["zone": zone, "now": now] as Fields)) ?? .nothing }

    /// The user clicked one of those that a card asks about.
    public func pick(id: String, now: UInt64) -> FfiTalkOrder { (try? ask("pick", ["id": id, "now": now] as Fields)) ?? .nothing }

    /// Undo on the card of a reminder that was changed.
    public func takeBack(id: String) -> FfiTalkOrder { (try? ask("take_back", id)) ?? .nothing }

    /// The user clicked the button of a card with a new text.
    public func replace() -> FfiTalkOrder { (try? ask("replace")) ?? .nothing }

    public func stopTimer(id: UInt64, now: UInt64) { try? order("stop_timer", ["id": id, "now": now] as Fields) }

    public func receive(bytes: Data, now: UInt64) -> FfiHelperOrders {
        let orders: FfiHelperOrders? = try? result("receive") { reply in
            lend(bytes) { onset_mac_desk_receive(number, $0, $1, now, reply) }
        }
        return orders ?? FfiHelperOrders(open: nil, save: nil, restart: false)
    }

    public func reminderDone(id: String) { try? order("reminder_done", id) }

    public func retry() -> Data { (try? frame("retry")) ?? Data() }

    public func setAgenda(events: [FfiAgendaEvent], reminders: [FfiAgendaReminder], zone: FfiAgendaZone, now: UInt64) {
        try? order("set_agenda", ["events": events, "reminders": reminders, "zone": zone, "now": now] as Fields)
    }

    public func started() -> Data { (try? frame("started")) ?? Data() }

    public func stopConnecting() -> Data { (try? frame("stop_connecting")) ?? Data() }

    /// Answers with the setting to turn off.
    public func stopKind(now: UInt64) -> String? { (try? ask("stop_kind", now) as String?) ?? nil }

    public func talkDone(done: FfiTalkDone, now: UInt64) { try? order("talk_done", ["done": done, "now": now] as Fields) }

    /// See `Desk.talk_part` in blood/engine/helper.
    public func talkPart(id: UInt64, text: String) -> Bool { (try? ask("talk_part", ["id": id, "text": text] as Fields)) ?? false }

    /// A tool waits for a click, for question `id`. See blood/engine/helper/ask/offer.blood.
    public func toolAsks(id: UInt64, offer: FfiToolOffer, now: UInt64) -> Bool {
        (try? ask("tool_asks", ["id": id, "offer": offer, "now": now] as Fields)) ?? false
    }

    /// The user clicked on the button of the card. Whether that counts, and then `InflectHandle.allowTool` is next.
    public func allowTool(number: UInt64, now: UInt64) -> Bool { (try? ask("allow_tool", ["number": number, "now": now] as Fields)) ?? false }

    /// See `Desk.talk_started` in blood/engine/helper.
    public func talkStarted(now: UInt64) { try? order("talk_started", now) }

    /// See blood/engine/helper/ask/chat.blood for these four.
    public func chatStarted(shortcut: String) { try? order("chat_started", shortcut) }

    public func chatEnded(answersTheRest: Bool, now: UInt64) {
        try? order("chat_ended", ["answers_the_rest": answersTheRest, "now": now] as Fields)
    }

    public func chatWaits(words: String) -> Bool { (try? ask("chat_waits", words)) ?? false }

    public func nextWords(now: UInt64) -> String? { (try? ask("next_words", now) as String?) ?? nil }

    /// See `Desk.talked` in blood/engine/helper. `zone` covers the next 400 days here.
    public func talked(words: String, choice: FfiHelperSettings, service: String?, zone: FfiAgendaZone, now: UInt64) -> FfiTalkOrder {
        (try? ask("talked", ["words": words, "choice": choice, "service": service, "zone": zone, "now": now] as Fields)) ?? .nothing
    }

    /// Answers with the setting to turn on again.
    public func undoStop() -> String? { (try? ask("undo_stop") as String?) ?? nil }

    public func view(choice: FfiHelperSettings, screen: FfiHelperScreen, now: UInt64) -> FfiHelperView {
        (try? ask("view", ["choice": choice, "screen": screen, "now": now] as Fields))
            ?? FfiHelperView(
                machines: [], attempt: nil, notRevoked: false, waiting: [], coming: [], alert: nil, heldBack: false,
                wakeAt: nil, wantsSomebody: false, readAgain: false, told: nil)
    }
}

/// `search` is `webSearch` of the settings.
public func answersConsent(service: FfiProviderConfig, search: String?) -> String {
    (try? words("answers_consent", ["service": service, "search": search] as Fields)) ?? ""
}

/// The label of the switch that lets this service answer questions, and what it then gets.
public func answersWith(service: String) -> String { (try? words("answers_with", service)) ?? "" }

public func connectionsMissing(names: [String]) -> String { (try? words("connections_missing", names)) ?? "" }
public func answersUse(service: String) -> String { (try? words("answers_use", service)) ?? "" }

/// How to find the live chat.
public func chatHint(shortcut: String) -> String { (try? words("chat_hint", shortcut)) ?? "" }

public func askHint(shortcut: String) -> String { (try? words("ask_hint", shortcut)) ?? "" }

/// The id of the connected service to suggest for answering questions.
public func suggestedAnswers(settings: FfiSettings) -> String? {
    (try? words("suggested_answers", SettingsOnTheWire(settings)) as String?) ?? nil
}

public func appBundleId() -> String { (try? words("app_bundle_id")) ?? "" }

/// Above the apps of Auto while another mode is picked.
public func autoAppsNotInUse(mode: String) -> String { (try? words("auto_apps_not_in_use", mode)) ?? "" }

/// The mode Auto uses, or would use, in `app`.
public func autoChoice(settings: FfiSettings, app: FfiAppContext?) -> FfiStyleChoice {
    (try? words("auto_choice", ["settings": SettingsOnTheWire(settings), "app": app] as Fields)) ?? FfiStyleChoice(appName: nil, style: nil, modeId: settings.mode)
}

/// The name of the control that sets the mode in `app`.
public func autoModeIn(app: String) -> String { (try? words("auto_mode_in", app)) ?? "" }

/// The value of `warm.unload_after_idle_secs` that says "automatic".
public func automaticIdleSecs() -> UInt32 { (try? words("automatic_idle_secs")) ?? 0 }

public func buildInfo() -> FfiBuildInfo { (try? words("build_info")) ?? FfiBuildInfo(version: "", build: 0, channel: .dev, isDev: true) }

public func checkForUpdate(channel: FfiUpdateChannel) throws -> FfiUpdateCheckOutcome { try words("check_for_update", channel) }

public func coreVersion() -> String { buildInfo().version }

/// The built-in app style rules and switch setting for a fresh install.
public func defaultAppStyles() -> FfiAppStyles { (try? words("default_app_styles")) ?? FfiAppStyles(enabled: true, rules: []) }

/// The settings of a fresh install, for a shell that keeps its own copy of them.
public func defaultSettings() -> FfiSettings {
    let found: SettingsOnTheWire? = try? words("default_settings")
    return found?.whole ?? noSettings
}

public func defaultUpdateSettings() -> FfiUpdateSettings { (try? words("default_update_settings")) ?? FfiUpdateSettings(channel: .stable, autoCheck: true) }

public func downloadUpdate(update: FfiAvailableUpdate, stagingDir: String) throws -> FfiStagedUpdate {
    try words("download_update", ["update": update, "staging_dir": stagingDir] as Fields)
}

public func fixSlipsConsent(name: String, replaces: String?) -> String {
    (try? words("fix_slips_consent", ["name": name, "replaces": replaces] as Fields)) ?? ""
}

public func fixWord(text: String, heard: String, meant: String) -> String? {
    (try? words("fix_word", ["text": text, "heard": heard, "meant": meant] as Fields) as String?) ?? nil
}

public func formatDeliveryConfirmation(pasted: Bool, appName: String?, style: FfiStyle?) -> String {
    (try? words("format_delivery_confirmation", ["pasted": pasted, "app_name": appName, "style": style] as Fields)) ?? ""
}

public func formatHotkeyBinding(binding: FfiHotkeyBinding) -> String { (try? words("format_hotkey_binding", binding)) ?? "" }

public func formatHotkeySymbols(binding: FfiHotkeyBinding) -> String { (try? words("format_hotkey_symbols", binding)) ?? "" }

public func helperConnected(name: String) -> String { (try? words("helper_connected", name)) ?? "" }

public func widgetLeft(count: UInt64) -> String { (try? words("widget_left", count)) ?? "" }
public func helperMore(count: UInt64) -> String { (try? words("helper_more", count)) ?? "" }

public func helperWaitingCount(count: UInt64) -> String { (try? words("helper_waiting_count", count)) ?? "" }

/// The name a shortcut has for a key, from the number macOS gives its place on the keyboard.
public func hotkeyKeyName(keyCode: UInt16) -> String? { (try? words("hotkey_key_name", keyCode) as String?) ?? nil }

/// The languages to choose from with a speech model that lists `modelLanguages`, and the one in
/// use when `choice` is what the settings hold.
public func languageMenu(choice: String?, modelLanguages: [String]) -> FfiLanguageMenu {
    (try? words("language_menu", ["choice": choice, "model_languages": modelLanguages] as Fields)) ?? FfiLanguageMenu(choices: [], current: choice ?? "", note: nil)
}

/// `chosen` is the model that the settings name for this computer.
public func languageModels(installed: [FfiInstalledModel], chosen: String?) -> FfiLanguageModels {
    (try? words("language_models", ["installed": installed, "chosen": chosen] as Fields)) ?? FfiLanguageModels(inUse: nil, about: "", needed: nil)
}

public func learnedWord(term: String) -> String { (try? words("learned_word", term)) ?? "" }

/// What Onset does in the app in front, under the modes of the menu.
public func modeInUse(onAuto: Bool, mode: String, app: String?) -> String {
    (try? words("mode_in_use", ["auto": onAuto, "mode": mode, "app": app] as Fields)) ?? ""
}

public func modeSummary(kind: FfiModeKind) -> String { (try? words("mode_summary", kind)) ?? "" }

public func modelBestFor(id: String) -> String? { (try? words("model_best_for", id) as String?) ?? nil }

/// What to show before a model with this license is downloaded, when its license asks for it.
public func modelLicense(license: String) -> FfiModelLicense? { (try? words("model_license", license) as FfiModelLicense?) ?? nil }

public func modelsServicesAbout(connected: Bool) -> String { (try? words("models_services_about", connected)) ?? "" }

public func modelsSpeechAbout(installed: Bool, inUse: Bool) -> String {
    (try? words("models_speech_about", ["installed": installed, "in_use": inUse] as Fields)) ?? ""
}

/// Whether the mode cannot do what it says without the built-in language model.
public func needsLocalModel(mode: FfiMode) -> Bool { (try? words("needs_local_model", mode)) ?? false }

/// What became of words that were not pasted, for the bar.
public func notPastedLine(reason: FfiNotPastedReason, blockedBy: String?, saved: Bool) -> String {
    (try? words("not_pasted_line", ["reason": reason, "blocked_by": blockedBy, "saved": saved] as Fields)) ?? ""
}

/// Why words were not pasted, for History.
public func notPastedReason(reason: FfiNotPastedReason, blockedBy: String?) -> String {
    (try? words("not_pasted_reason", ["reason": reason, "blocked_by": blockedBy] as Fields)) ?? ""
}

/// The mode Auto uses, or would use, in the apps no rule names.
public func otherAppsMode(settings: FfiSettings) -> String { (try? words("other_apps_mode", SettingsOnTheWire(settings))) ?? "" }

/// `model` is the speech model in use, and `installed` the ids of the models that are there.
public func ownVoiceAbout(on: Bool, model: FfiModelSpec?, installed: [String]) -> FfiOwnVoiceAbout {
    (try? words("own_voice_about", ["on": on, "model": model, "installed": installed] as Fields)) ?? FfiOwnVoiceAbout(help: "", available: false, modelId: "")
}

public func parseHotkeyBinding(input: String) throws -> FfiHotkeyBinding { try words("parse_hotkey_binding", input) }

/// The settings after the user picks Auto, or one mode for every app.
public func pickMode(settings: FfiSettings, pick: FfiModePick) -> FfiSettings {
    let picked: SettingsOnTheWire? = try? words("pick_mode", ["settings": SettingsOnTheWire(settings), "pick": pick] as Fields)
    return picked?.whole ?? settings
}

/// What every list of modes marks as picked: Auto, or one mode.
public func pickedMode(settings: FfiSettings) -> FfiModePick { (try? words("picked_mode", SettingsOnTheWire(settings))) ?? .mode(id: settings.mode) }

public func providerPresets() -> [FfiProviderPreset] { (try? words("provider_presets")) ?? [] }

public func releasesPageUrl() -> String { (try? words("releases_page_url")) ?? "" }

public func rewritingModelAbout(id: String, size: String) -> String? {
    (try? words("rewriting_model_about", ["id": id, "size": size] as Fields) as String?) ?? nil
}

public func serviceDisconnectQuestion(name: String) -> String { (try? words("service_disconnect_question", name)) ?? "" }

public func serviceUsage(modes: [String], fixesSlips: Bool) -> String {
    (try? words("service_usage", ["modes": modes, "fixes_slips": fixesSlips] as Fields)) ?? ""
}

/// Under a connected service: when Onset uses it.
public func serviceUsedFor(name: String) -> String { (try? words("service_used_for", name)) ?? "" }

/// The settings with another mode for the apps no rule names. What is picked stays.
public func setOtherAppsMode(settings: FfiSettings, id: String) -> FfiSettings {
    let chosen: SettingsOnTheWire? = try? words("set_other_apps_mode", ["settings": SettingsOnTheWire(settings), "id": id] as Fields)
    return chosen?.whole ?? settings
}

public func settingDescriptors() -> [FfiSettingDescriptor] { (try? words("setting_descriptors")) ?? [] }

public func sharedCopy() -> FfiSharedCopy { (try? words("shared_copy")) ?? FfiSharedCopy() }

public func shortcutHint(shortcut: String, activation: FfiActivation) -> String {
    (try? words("shortcut_hint", ["shortcut": shortcut, "activation": activation] as Fields)) ?? ""
}

/// What is wrong with the shortcuts in `settings` together, in words for the user.
public func shortcutProblem(settings: FfiSettings) -> String? {
    (try? words("shortcut_problem", SettingsOnTheWire(settings)) as String?) ?? nil
}

/// How a dictation in History got its mode from Auto.
public func styleOrigin(style: FfiStyle, rule: String, appChanged: Bool) -> String {
    (try? words("style_origin", ["style": style, "rule": rule, "app_changed": appChanged] as Fields)) ?? ""
}

/// When the next automatic check starts after one that got its answer.
public func updateCheckIntervalSecs(channel: FfiUpdateChannel) -> UInt64 {
    (try? words("update_check_interval_secs", channel)) ?? 24 * 60 * 60
}

/// The words for one step of an update.
public func updateLine(line: FfiUpdateLine) -> String { (try? words("update_line", line)) ?? "" }

/// When the next automatic check starts after `failures` in a row that got no answer.
public func updateRetryDelaySecs(failures: UInt32) -> UInt64 { (try? words("update_retry_delay_secs", failures)) ?? 15 * 60 }

public func updatesDir(dataDir: String?) throws -> String { try words("updates_dir", dataDir) }

public func verifyStagedUpdate(staged: FfiStagedUpdate) throws { let _: Done = try words("verify_staged_update", staged) }

/// Whether the selected mode, or a style a rule may choose, needs the built-in language model.
public func wantsLocalModel(selected: FfiMode, styles: FfiAppStyles) -> Bool {
    (try? words("wants_local_model", ["selected": selected, "styles": styles] as Fields)) ?? false
}

/// What to read from the calendar and the reminders at this time.
public func agendaSpan(zone: FfiAgendaZone, now: UInt64) -> FfiAgendaSpan {
    (try? words("agenda_span", ["zone": zone, "now": now] as Fields)) ?? FfiAgendaSpan(from: now, to: now)
}

/// The pause before a helper that ended by itself is started again.
public func helperRestartPauseMs(ends: UInt32) -> UInt64 { (try? words("helper_restart_pause_ms", ends)) ?? 60_000 }


// The way into Blood.

private let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "app.onset.mac", category: "engine")

/// What the user reads after a trap. It cannot come from the engine like every other word.
private let trapped = FfiError.Internal(message: "Something went wrong inside Onset. Try again.")

/// `part` gets what comes before the answer.
private func engine<Value: Decodable>(
    _ number: UInt64, _ call: String, _ input: some Encodable, part: (String) -> Void = { _ in }
) throws -> Value {
    let input = try written(input)
    return try withoutActuallyEscaping(part) { part in
        try withUnsafePointer(to: part) { part in
            var parts = onset_ffi_host_Reply(context: UnsafeMutableRawPointer(mutating: part)) { context, piece, length in
                guard let context, let piece else { return }
                let text = String(decoding: UnsafeBufferPointer(start: piece, count: length), as: UTF8.self)
                context.assumingMemoryBound(to: ((String) -> Void).self).pointee(text)
            }
            return try result(call) { reply in
                lend(Data(call.utf8)) { name, nameLength in
                    lend(input) { onset_mac_engine(number, name, nameLength, $0, $1, &parts, reply) }
                }
            }
        }
    }
}

private func end(_ number: UInt64, _ shell: Shell) {
    // A call that trapped keeps its share of the engine, and then the end waits for nobody. This stops it all the same.
    let stopped: Done? = try? engine(number, "shutdown", true)
    guard stopped != nil, checked("end", { onset_mac_end(number) }) != nil else { return }
    Unmanaged.passUnretained(shell).release()
}

/// For the first pages of a new installation, when even the defaults do not come.
private let noSettings = FfiSettings(
    hotkey: FfiHotkeyBinding(modifiers: [.rightOption], key: nil), activation: .holdAndDoubleTap, micDevice: nil,
    speechModel: nil, spokenLanguage: nil, mode: "clean", modeForOtherApps: nil, modes: [], providers: [],
    paste: FfiPasteBehavior(pasteAtCursor: true, restoreClipboard: true),
    pasteLast: FfiPasteLast(enabled: false, shortcut: FfiHotkeyBinding(modifiers: [.control, .command], key: "V")),
    warm: FfiWarmPolicy(unloadAfterIdleSecs: nil, prerollMs: 0),
    history: FfiHistoryPolicy(enabled: true, maxEntries: nil, retentionDays: nil), llmTimeoutMs: 8_000, sounds: true,
    launchAtLogin: false, learnFromEdits: true, smartFormatting: true, readScreen: true,
    appStyles: FfiAppStyles(enabled: true, rules: []), liveWords: true, fixSlips: nil, ownVoice: false,
    updates: FfiUpdateSettings(channel: .stable, autoCheck: true),
    helper: FfiHelperSettings(
        waiting: true, finished: true, failed: true, servers: [], calendar: false, events: true, flights: true, evening: true,
        reminders: false, due: true, today: true, brief: false, told: [], talk: false,
        talkShortcut: FfiHotkeyBinding(modifiers: [.rightCommand], key: nil), answers: nil,
        readThreads: false, writeThreads: false, readWindow: false, webSearch: nil))

/// Several values for one call.
private struct Fields: Encodable, ExpressibleByDictionaryLiteral {
    let all: [(String, any Encodable)]

    init(dictionaryLiteral all: (String, any Encodable)...) { self.all = all }

    func encode(to encoder: Encoder) throws {
        var it = encoder.container(keyedBy: WireKey.self)
        for (name, value) in all { try it.encode(value, forKey: WireKey(stringValue: name)) }
    }
}

/// The answer of a call that has none.
private struct Done: Decodable {}

private func words<Value: Decodable>(_ call: String) throws -> Value { try words(call, true) }

/// A call that needs no engine.
private func words<Value: Decodable>(_ call: String, _ input: some Encodable) throws -> Value {
    let input = try written(input)
    let look = UInt64(UInt(bitPattern: unsafeBitCast(signatureFits, to: UnsafeRawPointer.self)))
    return try result(call) { reply in
        lend(Data(call.utf8)) { name, nameLength in
            lend(input) { onset_mac_words(name, nameLength, $0, $1, look, reply) }
        }
    }
}

/// Runs a call, or says why there is no result. The record of a trap is of this thread and of the last call on it.
private func checked<Result>(_ name: String, _ call: () -> Result) -> Result? {
    let result = call()
    guard onset_last_trap_code() != 0 else { return result }
    // Where in the code and which numbers, never a text.
    log.fault("Blood trapped in \(name, privacy: .public): \(String(cString: onset_last_trap_msg()), privacy: .public)")
    return nil
}

/// The bytes a call hands to its reply. Throws what the engine says no with.
private func answered(_ name: String, _ call: (UnsafePointer<onset_ffi_host_Reply>) -> Int32) throws -> Data {
    var bytes = Data()
    let status = withUnsafeMutablePointer(to: &bytes) { bytes in
        var reply = onset_ffi_host_Reply(context: bytes) { context, piece, length in
            guard let context, let piece else { return }
            context.assumingMemoryBound(to: Data.self).pointee.append(piece, count: length)
        }
        return checked(name) { call(&reply) }
    }
    switch status {
    case 1: return bytes
    case 2:
        let why: FfiError = try readOrSay(name, bytes)
        throw why
    default: throw trapped
    }
}

private func result<Value: Decodable>(_ name: String, _ call: (UnsafePointer<onset_ffi_host_Reply>) -> Int32) throws -> Value {
    try readOrSay(name, answered(name, call))
}

/// Only a fault in this folder makes this fail, so it names the place and not the text.
private func readOrSay<Value: Decodable>(_ name: String, _ json: Data) throws -> Value {
    do { return try read(json) } catch {
        log.fault("the answer to \(name, privacy: .public) is no \(String(describing: Value.self), privacy: .public)")
        assertionFailure("\(name): \(error)")
        throw trapped
    }
}

/// The bytes of `data`, for as long as `use` runs.
private func lend<Result>(_ data: Data, _ use: (UnsafePointer<UInt8>?, Int) -> Result) -> Result {
    #if DEBUG
    // No bytes, but a length: Blood refuses that with a trap as it does any fault of its own.
    if let mark = ProcessInfo.processInfo.environment["ONSET_TRAP_IN"], data == Data(mark.utf8) { return use(nil, 1) }
    #endif
    return data.withUnsafeBytes { use($0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
}

/// Ed25519 by CryptoKit, for the signature of an update.
private let signatureFits: @convention(c) (
    UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int
) -> Int32 = { key, keyLength, signed, signedLength, signature, signatureLength in
    guard let key = try? Curve25519.Signing.PublicKey(rawRepresentation: UnsafeBufferPointer(start: key, count: keyLength))
    else { return 0 }
    let fits = key.isValidSignature(
        UnsafeBufferPointer(start: signature, count: signatureLength), for: UnsafeBufferPointer(start: signed, count: signedLength))
    return fits ? 1 : 0
}

/// Whom the engine calls. It lives as long as the engine does.
private final class Shell: Sendable {
    private let observer = OSAllocatedUnfairLock<FfiEngineObserver?>(initialState: nil)

    func set(_ new: FfiEngineObserver?) { observer.withLock { $0 = new } }

    /// The call happens outside of the lock.
    var now: FfiEngineObserver? { observer.withLock { $0 } }

    static func at(_ context: UnsafeMutableRawPointer?) -> Shell? {
        context.map { Unmanaged<Shell>.fromOpaque($0).takeUnretainedValue() }
    }
}

private let levelCame: @convention(c) (UnsafeMutableRawPointer?, Float, Float) -> Void = { context, rms, peak in
    Shell.at(context)?.now?.onAudioLevel(level: FfiAudioLevel(rms: rms, peak: peak))
}

private let newsCame: @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void = { context, bytes, length in
    guard let observer = Shell.at(context)?.now, let bytes else { return }
    // No thread of Blood has a pool of its own.
    autoreleasepool {
        guard let news: News = try? readOrSay("news", Data(bytes: bytes, count: length)) else { return }
        news.tell(observer)
    }
}

/// See `Told` in blood/ffi/mac/app.blood.
private enum News: Decodable {
    case status(FfiEngineStatus), partialText(String), finished(FfiHistoryEntry), saved(FfiHistoryEntry), unsaved(FfiHistoryEntry)
    case style(FfiStyleChoice), learned(FfiLearnedWord), talkStarted, talk(String), chatStarted, chatEnded(Bool), escape
    case download(FfiDownloadProgress), error(FfiError)

    private enum CodingKeys: CodingKey { case what, it }

    init(from decoder: Decoder) throws {
        let all = try decoder.container(keyedBy: CodingKeys.self)
        func it<Value: Decodable>() throws -> Value { try all.decode(Value.self, forKey: .it) }
        switch try all.decode(String.self, forKey: .what) {
        case "status": self = .status(try it())
        case "partial_text": self = .partialText(try it())
        case "finished": self = .finished(try it())
        case "saved": self = .saved(try it())
        case "unsaved": self = .unsaved(try it())
        case "style": self = .style(try it())
        case "learned": self = .learned(try it())
        case "talk_started": self = .talkStarted
        case "talk": self = .talk(try it())
        case "chat_started": self = .chatStarted
        case "chat_ended": self = .chatEnded(try it())
        case "escape": self = .escape
        case "download": self = .download(try it())
        case "error": self = .error(try it())
        default: throw DecodingError.dataCorruptedError(forKey: .what, in: all, debugDescription: "nobody knows these news")
        }
    }

    func tell(_ observer: FfiEngineObserver) {
        switch self {
        case let .status(status): observer.onStatusChanged(status: status)
        case let .partialText(text): observer.onPartialText(text: text)
        case let .finished(entry): observer.onDictationFinished(entry: entry)
        case let .saved(entry): observer.onDictationSaved(entry: entry)
        case let .unsaved(entry): observer.onDictationUnsaved(entry: entry)
        case let .style(choice): observer.onStyleChosen(choice: choice)
        case let .learned(word): observer.onWordLearned(word: word)
        case .talkStarted: observer.onTalkStarted()
        case let .talk(words): observer.onTalk(words: words)
        case .chatStarted: observer.onChatStarted()
        case let .chatEnded(answersTheRest): observer.onChatEnded(answersTheRest: answersTheRest)
        case .escape: observer.onEscape()
        case let .download(progress): observer.onDownloadProgress(progress: progress)
        case let .error(error): observer.onError(error: error)
        }
    }
}
