// Calls every function of InflectCore with made-up data and prints what comes back. `core.sh` runs it with the Rust and
// with the Blood engine and compares the two. It listens for no key, asks for no permission, plays a recording in place
// of the microphone and keeps away from the Keychain.
//
//   core FOLDER        all of it, in a data folder with made-up History
//   core FOLDER traps  what comes back when every call traps (debug build of the Blood side, ONSET_TRAP_IN)
//   core FOLDER calls|saves|engines
//                      the same many times over, and the memory after each round
//   core FOLDER dictate N SECONDS
//                      N dictations of INFLECT_AUDIO_WAV with a real model, released after SECONDS
//   core FOLDER write  settings, words and History for the other engine to read
//   core FOLDER read   what the other one wrote
import Foundation
import InflectCore

setvbuf(stdout, nil, _IOLBF, 0)
let folder = CommandLine.arguments[1]
let what = CommandLine.arguments.count > 2 ? CommandLine.arguments[2] : "all"

/// The data folder has another name in each run, and ids and times are new each time.
func plain(_ text: String) -> String {
    var text = text.replacingOccurrences(of: folder, with: "HOME")
    for (pattern, name) in [
        (#"\b(mode|provider|vocab|word|app|history)[-_][0-9a-f]{8,}[-0-9a-f]*"#, "ID"), (#"\b[0-9a-f]{12,}(-[0-9a-f]+)*"#, "ID"),
        (#"\b1[0-9]{12}\b"#, "TIME"), (#"\b1[0-9]{9}\b"#, "TIME"),
    ] {
        text = text.replacingOccurrences(of: pattern, with: name, options: .regularExpression)
    }
    return text
}

func say<Value>(_ name: String, _ value: @autoclosure () throws -> Value) {
    do { print(name, plain(String(reflecting: try value()))) } catch { print(name, "FAILED", plain(String(reflecting: error))) }
}

final class Parts: FfiAnswerParts {
    func onPart(text: String) { print("part", text) }
}

final class Listener: FfiEngineObserver, @unchecked Sendable {
    private let lock = NSLock()
    private var all: [String] = []
    private(set) var levels = 0
    let entry = DispatchSemaphore(value: 0)
    let failed = DispatchSemaphore(value: 0)

    var news: [String] { lock.withLock { all } }
    private func add(_ line: String) { lock.withLock { if all.last != line { all.append(line) } } }

    func onStatusChanged(status: FfiEngineStatus) { add("status \(status)") }
    func onAudioLevel(level: FfiAudioLevel) { lock.withLock { levels += 1 } }
    func onPartialText(text: String) {}
    func onDictationFinished(entry: FfiHistoryEntry) { add("finished \(entry.finalText)"); self.entry.signal() }
    func onDictationSaved(entry: FfiHistoryEntry) { add("saved \(entry.status) \(entry.finalText)"); self.entry.signal() }
    func onDictationUnsaved(entry: FfiHistoryEntry) { add("unsaved \(entry.status) \(entry.finalText)"); self.entry.signal() }
    func onTalkStarted() { add("talk started") }
    func onTalk(words: String) { add("talk \(words)") }
    func onChatStarted() { add("chat started") }
    func onChatEnded(answersTheRest: Bool) { add("chat ended \(answersTheRest)") }
    func onEscape() { add("escape") }
    func onStyleChosen(choice: FfiStyleChoice) { add("style") }
    func onWordLearned(word: FfiLearnedWord) { add("learned \(word.term)") }
    func onDownloadProgress(progress: FfiDownloadProgress) {
        if case .downloading = progress.phase { return }
        add("download \(progress.modelId) \(progress.phase)")
    }
    func onError(error: FfiError) { add("error \(error)"); failed.signal() }
}

let clean = FfiMode(id: "clean", name: "Clean", kind: .clean, polish: .rules)
let own = FfiMode(id: "notes", name: "Notes", kind: .custom(instructions: "Write \"short\" notes.\nÄ € 🙂"), polish: .llm(providerId: "local"))
let terminal = FfiAppContext(bundleId: "com.apple.Terminal", appName: "Terminal", windowTitle: "zsh", isSecureField: false)
let speech = FfiModelSpec(
    id: "speech-a", kind: .speech, name: "Speech A", source: .huggingFace(repo: "a/b", revision: "main", filename: "a.gguf"),
    sha256: String(repeating: "a", count: 64), sizeBytes: 1_234_567_890, license: "MIT", languages: ["en", "de"],
    capabilities: FfiModelCapabilities(vocabularyHints: true, wordTimings: true, streaming: false), description: "One",
    recommended: true, benchmarks: FfiModelBenchmarks(label: "x", wordErrors: 1, referenceWords: 100, medianInferMs: nil))
let zone = FfiAgendaZone(offsets: [FfiAgendaOffset(since: 0, seconds: 3600)], twelveHours: false)
let now: UInt64 = 1_798_000_000_000
let choice = defaultSettings().helper

func words() {
    say("appBundleId", appBundleId())
    for kind in [FfiProviderKind.anthropic(model: "m", keyRef: "k"), .chatGpt(model: "m", keyRef: "k"), .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", keyRef: nil)] {
        for search in [nil, "parallel"] { say("answersConsent", answersConsent(service: FfiProviderConfig(id: "a", name: "Claude", kind: kind), search: search)) }
    }
    say("answersWith", answersWith(service: "Claude"))
    say("answersUse", answersUse(service: "Claude"))
    say("askHint", askHint(shortcut: "Right ⌘"))
    say("suggestedAnswers", suggestedAnswers(settings: defaultSettings()))
    say("autoAppsNotInUse", autoAppsNotInUse(mode: "Casual"))
    say("autoModeIn", autoModeIn(app: "Mail"))
    say("automaticIdleSecs", automaticIdleSecs())
    say("buildInfo", buildInfo())
    say("coreVersion", coreVersion())
    say("defaultAppStyles", defaultAppStyles())
    let settings = defaultSettings()
    say("defaultSettings", settings)
    say("defaultUpdateSettings", defaultUpdateSettings())
    for app in [nil, terminal, FfiAppContext(bundleId: nil, appName: "", windowTitle: nil, isSecureField: true)] {
        say("autoChoice", autoChoice(settings: settings, app: app))
    }
    say("fixSlipsConsent", fixSlipsConsent(name: "Claude", replaces: nil))
    say("fixSlipsConsent", fixSlipsConsent(name: "Claude", replaces: "ChatGPT"))
    say("fixWord", fixWord(text: "open note secret now", heard: "note secret", meant: "NoteSector"))
    say("fixWord", fixWord(text: "nothing here", heard: "note secret", meant: "NoteSector"))
    for style in [nil, FfiStyle.professional, .casual, .prompt] {
        for app in [nil, "Mail"] {
            for pasted in [true, false] { say("formatDeliveryConfirmation", formatDeliveryConfirmation(pasted: pasted, appName: app, style: style)) }
        }
    }
    for text in ["RightOption", "Control+Command+V", "Control+Option+Space", "Fn", "Shift+A", "", "Banana", "Control+Control+A", "A+B+Command", "Command+F13", "cmd+ü"] {
        say("parseHotkeyBinding \(text)", try parseHotkeyBinding(input: text))
        if let binding = try? parseHotkeyBinding(input: text) {
            say("formatHotkeyBinding", formatHotkeyBinding(binding: binding))
            say("formatHotkeySymbols", formatHotkeySymbols(binding: binding))
        }
    }
    for modifier in [FfiModifier.control, .leftControl, .rightControl, .option, .leftOption, .rightOption, .shift, .leftShift, .rightShift, .command, .leftCommand, .rightCommand, .fn] {
        say("symbols \(modifier)", formatHotkeySymbols(binding: FfiHotkeyBinding(modifiers: [modifier], key: nil)))
    }
    for code in UInt16(0)...130 { say("hotkeyKeyName \(code)", hotkeyKeyName(keyCode: code)) }
    say("helperConnected", helperConnected(name: "Mac mini"))
    for count in [UInt64(0), 1, 7, .max] {
        say("helperMore", helperMore(count: count))
        say("helperWaitingCount", helperWaitingCount(count: count))
    }
    for ends in [UInt32(0), 1, 5, 9, 40, .max] { say("helperRestartPauseMs", helperRestartPauseMs(ends: ends)) }
    for language in [nil, "en", "de", "auto", "xx"] {
        for all in [[], ["en"], ["en", "de", "fr"]] { say("languageMenu", languageMenu(choice: language, modelLanguages: all)) }
    }
    var qwen = speech
    (qwen.id, qwen.kind, qwen.name) = ("qwen", .llm, "Qwen")
    let installed = FfiInstalledModel(spec: qwen, path: "/m/qwen.gguf", sizeBytes: 7, sha256: nil, installedAt: 5)
    say("languageModels", languageModels(installed: [], chosen: nil))
    say("languageModels", languageModels(installed: [installed], chosen: nil))
    say("languageModels", languageModels(installed: [installed], chosen: "qwen"))
    say("learnedWord", learnedWord(term: "Fable"))
    for app in [nil, "Mail"] { for auto in [true, false] { say("modeInUse", modeInUse(onAuto: auto, mode: "Casual", app: app)) } }
    for kind in [FfiModeKind.raw, .clean, .professional, .custom(instructions: "x"), .casual, .prompt] {
        say("modeSummary", modeSummary(kind: kind))
        say("needsLocalModel", needsLocalModel(mode: FfiMode(id: "x", name: "X", kind: kind, polish: .llm(providerId: "local"))))
    }
    for license in ["MIT", "gemma", "Apache-2.0", "llama3.2", ""] { say("modelLicense", modelLicense(license: license)) }
    for connected in [true, false] { say("modelsServicesAbout", modelsServicesAbout(connected: connected)) }
    for (there, used) in [(true, true), (true, false), (false, false), (false, true)] { say("modelsSpeechAbout", modelsSpeechAbout(installed: there, inUse: used)) }
    for reason in [FfiNotPastedReason.deliveryFailed, .secureField] {
        for app in [nil, "Terminal"] {
            say("notPastedReason", notPastedReason(reason: reason, blockedBy: app))
            for saved in [true, false] { say("notPastedLine", notPastedLine(reason: reason, blockedBy: app, saved: saved)) }
        }
    }
    say("otherAppsMode", otherAppsMode(settings: settings))
    for on in [true, false] {
        for model in [nil, speech] { for all in [[], ["nemotron-3-diarization"]] { say("ownVoiceAbout", ownVoiceAbout(on: on, model: model, installed: all)) } }
    }
    for pick in [FfiModePick.auto, .mode(id: "casual"), .mode(id: "nobody")] {
        let picked = pickMode(settings: settings, pick: pick)
        say("pickMode", picked)
        say("pickedMode", pickedMode(settings: picked))
        say("setOtherAppsMode", setOtherAppsMode(settings: picked, id: "professional"))
        say("wantsLocalModel", wantsLocalModel(selected: own, styles: picked.appStyles))
    }
    let presets = providerPresets()
    say("providerPresets", presets)
    say("releasesPageUrl", releasesPageUrl())
    say("updatesDir", try updatesDir(dataDir: folder))
    say("serviceDisconnectQuestion", serviceDisconnectQuestion(name: "Claude"))
    for name in ["Claude", "ChatGPT", ""] { say("serviceUsedFor", serviceUsedFor(name: name)) }
    for modes in [[], ["Prompt"], ["Prompt", "Notes", "Clean"]] { for fixes in [true, false] { say("serviceUsage", serviceUsage(modes: modes, fixesSlips: fixes)) } }
    say("settingDescriptors", settingDescriptors())
    say("sharedCopy", sharedCopy())
    for activation in [FfiActivation.hold, .toggle, .holdAndDoubleTap] { say("shortcutHint", shortcutHint(shortcut: "⌥", activation: activation)) }
    say("shortcutProblem", shortcutProblem(settings: settings))
    var clash = settings
    (clash.pasteLast.enabled, clash.pasteLast.shortcut) = (true, clash.hotkey)
    say("shortcutProblem", shortcutProblem(settings: clash))
    for style in [FfiStyle.professional, .casual, .prompt] { for changed in [true, false] { say("styleOrigin", styleOrigin(style: style, rule: "Mail", appChanged: changed)) } }
    for channel in [FfiUpdateChannel.stable, .nightly] { say("updateCheckIntervalSecs", updateCheckIntervalSecs(channel: channel)) }
    for failures in UInt32(0)...4 { say("updateRetryDelaySecs", updateRetryDelaySecs(failures: failures)) }
    let lines: [FfiUpdateLine] = [
        .checkWaits, .checking, .upToDate, .downloading(version: "1.2"), .ready(version: "1.2"), .installWaits(version: "1.2"),
        .installing(version: "1.2"), .newerFormat, .checkFailed(reason: "why"), .downloadFailed(reason: "why"),
        .installFailed(reason: "why"), .replaceByHand, .reopen, .done(version: "1.2"),
    ]
    for line in lines { say("updateLine", updateLine(line: line)) }
    for id in ["cohere-transcribe-2.0-nano", "nobody"] + presets.map(\.id) {
        say("modelBestFor", modelBestFor(id: id))
        say("rewritingModelAbout", rewritingModelAbout(id: id, size: "1 GB"))
    }
    say("agendaSpan", agendaSpan(zone: zone, now: now))
}

func update() {
    // A folder on this Mac, see `Checks/core.sh`.
    for channel in [FfiUpdateChannel.nightly, .stable] {
        say("checkForUpdate", try checkForUpdate(channel: channel))
        guard case let .available(update)? = try? checkForUpdate(channel: channel) else { continue }
        say("downloadUpdate", try downloadUpdate(update: update, stagingDir: folder + "/updates"))
        guard var staged = try? downloadUpdate(update: update, stagingDir: folder + "/updates") else { continue }
        say("verifyStagedUpdate", try verifyStagedUpdate(staged: staged))
        staged.sha256 = String(repeating: "0", count: 64)
        say("verifyStagedUpdate", try verifyStagedUpdate(staged: staged))
        var elsewhere = update
        elsewhere.assetUrl = "https://example.com/Onset.zip"
        say("downloadUpdate", try downloadUpdate(update: elsewhere, stagingDir: folder + "/updates"))
    }
}

func desk() {
    let desk = FfiHelperDesk(
        servers: [FfiHelperServer(server: "https://t3.example", name: "Mini")], told: [FfiHelperTold(key: 7, at: now, again: nil, own: true)])
    let screen = FfiHelperScreen(free: true, barFree: true, away: false, menuOpen: false, idleMs: 0)
    func frame(_ name: String, _ bytes: Data) { print(name, plain(String(decoding: bytes, as: UTF8.self))) }
    say("isNeeded", desk.isNeeded())
    say("known", desk.known())
    frame("started", desk.started())
    say("view", desk.view(choice: choice, screen: screen, now: now))
    let waiting = #"{"id":"a","server":"https://t3.example","state":"waiting","place":"onset","title":"Port it","line":"Which one?","time":1798000000000,"link":"/a"}"#
    for line in [
        #"{"event":"state","servers":[{"server":"https://t3.example","name":"Mini","state":"connected"}],"waiting":[]}"#,
        #"{"event":"waiting","item":\#(waiting)}"#, #"{"event":"sign_in","server":"https://t3.example","url":"https://t3.example/pair"}"#,
        #"{"event":"unreachable","server":"https://t3.example"}"#, "nonsense",
    ] {
        // Four bytes with the length, and the frame.
        var bytes = withUnsafeBytes(of: UInt32(line.utf8.count).littleEndian) { Data($0) }
        bytes.append(Data(line.utf8))
        say("receive", desk.receive(bytes: Data(bytes.prefix(9)), now: now))
        say("receive", desk.receive(bytes: Data(bytes.dropFirst(9)), now: now + 1))
        say("view", desk.view(choice: choice, screen: screen, now: now + 5_000))
    }
    say("link", desk.link(id: "a"))
    say("link", desk.link(id: "nobody"))
    desk.pointed(over: true, now: now + 6_000)
    desk.pointed(over: false, now: now + 7_000)
    desk.later(now: now + 8_000)
    desk.opened()
    var agenda = choice
    (agenda.calendar, agenda.reminders, agenda.talk, agenda.answers) = (true, true, true, "claude")
    desk.setAgenda(
        events: [FfiAgendaEvent(id: "e", title: "Review", place: "https://meet.google.com/abc-defg-hij", texts: ["Bring notes"], start: now + 300_000, end: now + 900_000, travelMs: 0, allDay: false, skipped: false)],
        reminders: [FfiAgendaReminder(id: "r", title: "Call", due: now + 60_000, wholeDay: false)], zone: zone, now: now)
    for later in [UInt64(0), 61_000, 240_000, 301_000] { say("view agenda", desk.view(choice: agenda, screen: screen, now: now + later)) }
    say("agendaLink", desk.agendaLink(id: "e", joins: true))
    say("agendaLink", desk.agendaLink(id: "e", joins: false))
    say("agendaLink", desk.agendaLink(id: "r", joins: false))
    say("stopKind", desk.stopKind(now: now + 302_000))
    say("undoStop", desk.undoStop())
    desk.reminderDone(id: "r")
    for words in ["take a screenshot of this window", "copy a screenshot", "remind me to water the plants tomorrow at nine", "what is on my calendar", "why is the sky blue", "open the thread", ""] {
        desk.talkStarted(now: now + 399_000)
        let order = desk.talked(words: words, choice: agenda, service: "Claude", zone: zone, now: now + 400_000)
        say("talked \(words)", order)
        if case let .ask(id, _, _, _, _) = order {
            say("talkPart", desk.talkPart(id: id, text: "**Because of"))
            say("talkPart", desk.talkPart(id: id + 1, text: "Late"))
            desk.talkDone(done: .answered(id: id, answer: "Because of the air."), now: now + 401_000)
            say("view answer", desk.view(choice: agenda, screen: screen, now: now + 401_000))
            desk.talkDone(done: .notAnswered(id: id, why: .offline), now: now + 401_000)
        }
        if case .remind = order { desk.talkDone(done: .reminded(id: "new"), now: now + 401_000) }
        if case .shot = order { desk.talkDone(done: .shotSaved(path: "/tmp/a.png"), now: now + 401_000) }
        say("view talk", desk.view(choice: agenda, screen: screen, now: now + 402_000))
        say("escape", desk.escape())
    }
    desk.clearAgenda()
    desk.ended()
    frame("connect", desk.connect(address: "t3.other.example"))
    say("view connect", desk.view(choice: choice, screen: screen, now: now))
    frame("stopConnecting", desk.stopConnecting())
    frame("retry", desk.retry())
    frame("disconnect", desk.disconnect(server: "https://t3.example"))
    say("view", desk.view(choice: choice, screen: screen, now: now))
}

/// A desk that waits for the answer to its question 1.
func asking() -> FfiHelperDesk {
    let desk = FfiHelperDesk(servers: [], told: [])
    _ = desk.talked(words: "why is the sky blue", choice: choice, service: "Claude", zone: zone, now: now)
    return desk
}

func engine(_ engine: InflectHandle, _ listener: Listener) {
    say("settings", engine.settings())
    say("status", engine.status())
    say("access", engine.access())
    for kind in [FfiPermissionKind.microphone, .accessibility, .inputMonitoring] { say("checkPermission", engine.checkPermission(kind: kind)) }
    say("diagnostics", engine.diagnostics())
    say("diagnosticsJson", try engine.diagnosticsJson())
    for one in settingDescriptors() {
        say("getSetting \(one.id)", try engine.getSetting(id: one.id))
        say("setSetting \(one.id)", try engine.setSetting(id: one.id, value: one.defaultValue))
    }
    say("getSetting", try engine.getSetting(id: "nobody"))
    say("setSetting", try engine.setSetting(id: "sounds", value: .number(value: nil)))
    say("setSetting", try engine.setSetting(id: "sounds", value: .bool(value: false)))
    say("getSetting", try engine.getSetting(id: "sounds"))
    say("listModes", engine.listModes())
    say("createMode", try engine.createMode(mode: own))
    say("createMode", try engine.createMode(mode: own))
    var renamed = own
    renamed.name = "Notes, \"short\""
    say("updateMode", try engine.updateMode(mode: renamed))
    say("deleteMode", try engine.deleteMode(id: "nobody"))
    say("listVocab", try engine.listVocab())
    let word = FfiVocabEntry(id: "", term: "NoteSector", heardAs: ["note secret"], source: .manual, enabled: true, hits: 0)
    say("createVocab", try engine.createVocab(entry: word))
    say("createVocab", try engine.createVocab(entry: word))
    if var saved = try? engine.listVocab().first {
        saved.heardAs.append("no sector")
        say("updateVocab", try engine.updateVocab(entry: saved))
        say("undoLearned", try engine.undoLearned(word: FfiLearnedWord(entryId: saved.id, term: saved.term, heard: "no sector", created: false)))
        say("listVocab", try engine.listVocab())
        say("polishText", try engine.polishText(text: "um open note secret please", modeId: "clean"))
        say("deleteVocab", try engine.deleteVocab(id: saved.id))
    }
    say("polishText", try engine.polishText(text: "um hello", modeId: "nobody"))
    say("deleteVocab", try engine.deleteVocab(id: "nobody"))
    for query in [
        FfiHistoryQuery(search: nil, modeId: nil, limit: nil, offset: nil, beforeId: nil),
        FfiHistoryQuery(search: "lamp", modeId: nil, limit: nil, offset: nil, beforeId: nil),
        FfiHistoryQuery(search: nil, modeId: "casual", limit: 2, offset: 1, beforeId: nil),
        FfiHistoryQuery(search: nil, modeId: nil, limit: 3, offset: nil, beforeId: "h3"),
    ] { say("queryHistory", try engine.queryHistory(query: query)) }
    say("historyEntry", try engine.historyEntry(id: "h2"))
    say("historyEntry", try engine.historyEntry(id: "nobody"))
    say("learnFromCorrection", try engine.learnFromCorrection(historyId: "h1", editedText: "Please ask Wrenfeld about the lamp."))
    say("learnFromCorrection", try engine.learnFromCorrection(historyId: "nobody", editedText: "x"))
    say("deleteHistoryEntry", try engine.deleteHistoryEntry(id: "h4"))
    say("deleteHistoryEntry", try engine.deleteHistoryEntry(id: "h4"))
    say("listModels", try engine.listModels())
    say("catalogModels", try engine.catalogModels())
    say("installedModels", try engine.installedModels())
    say("modelDiskUsage", try engine.modelDiskUsage())
    say("selectModel", try engine.selectModel(id: "nobody"))
    say("deleteModel", try engine.deleteModel(id: "nobody"))
    say("cancelModelDownload", try engine.cancelModelDownload(id: "nobody"))
    say("importLocalModel", try engine.importLocalModel(path: folder + "/nothing.gguf", kind: .speech))
    say("importLocalModel", try engine.importLocalModel(path: folder + "/settings.json", kind: nil))
    // A server that is not there.
    var local = speech
    local.source = .url(url: "http://127.0.0.1:9/a.gguf")
    say("startModelSpecDownload", try engine.startModelSpecDownload(spec: local))
    _ = listener.failed.wait(timeout: .now() + 10)
    say("lookupHuggingfaceModel", try engine.lookupHuggingfaceModel(urlOrRef: "not a link"))
    let provider = FfiProviderConfig(id: "mine", name: "Mine", kind: .openAiCompatible(baseUrl: "http://127.0.0.1:9/v1", model: "m", keyRef: nil))
    say("createProvider", try engine.createProvider(config: provider))
    if var saved = engine.settings().providers.first {
        say("testProvider", try engine.testProvider(id: saved.id))
        saved.name = "Ours"
        say("updateProvider", try engine.updateProvider(config: saved))
        say("answer", engine.answer(id: 1, system: "s", user: "u", window: false, desk: asking(), parts: Parts()))
        var settings = engine.settings()
        (settings.helper.answers, settings.helper.talk) = (saved.id, true)
        say("updateSettings", try engine.updateSettings(settings: settings))
        say("answer", engine.answer(id: 1, system: "s", user: "u", window: false, desk: asking(), parts: Parts()))
        say("deleteProvider", try engine.deleteProvider(id: saved.id))
        say("deleteProvider", try engine.deleteProvider(id: saved.id))
    }
    say("testProvider", try engine.testProvider(id: "nobody"))
    var settings = engine.settings()
    settings.appStyles.rules.append(FfiStyleRule(id: "app:com.example.a", name: "A", style: .casual, enabled: true, apps: ["com.example.a"], sites: [], builtIn: false))
    if let at = settings.appStyles.rules.firstIndex(where: \.builtIn) { settings.appStyles.rules[at].enabled = false }
    (settings.warm.unloadAfterIdleSecs, settings.history.maxEntries, settings.history.retentionDays) = (nil, 3, nil)
    say("updateSettings", try engine.updateSettings(settings: settings))
    say("settings", engine.settings())
    settings.hotkey = FfiHotkeyBinding(modifiers: [], key: "A")
    say("updateSettings", try engine.updateSettings(settings: settings))
    engine.appInFront(bundleId: "com.apple.Terminal", name: "Terminal")
    engine.appInFront(bundleId: nil, name: "")
    engine.logHotkeyArmState(state: .waitingForPermission, reason: nil)
    engine.logUpdate(step: .checkFailed, version: "1.2", reason: "no network in " + folder)
    say("endDictation", try engine.endDictation())
    say("cancelDictation", try engine.cancelDictation())
    say("stopIfNothingWaits", try engine.stopIfNothingWaits())
    say("ensureHotkeyActive", try engine.ensureHotkeyActive())
    say("stop", try engine.stop())
    say("beginDictation", try engine.beginDictation(trigger: .handsFree))
    say("clearHistory", try engine.clearHistory())
    say("queryHistory", try engine.queryHistory(query: FfiHistoryQuery(search: nil, modeId: nil, limit: nil, offset: nil, beforeId: nil)))
}

func gone(_ engine: InflectHandle) {
    say("shutdown", try engine.shutdown())
    say("shutdown", try engine.shutdown())
    say("status", engine.status())
    say("access", engine.access())
    say("diagnostics", engine.diagnostics())
    say("listVocab", try engine.listVocab())
    say("start", try engine.start())
    say("listModes", engine.listModes())
    say("stopIfNothingWaits", try engine.stopIfNothingWaits())
}

/// What the process has for itself, in KB.
func memory() -> UInt64 {
    var info = rusage_info_v4()
    _ = withUnsafeMutablePointer(to: &info) {
        $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(getpid(), RUSAGE_INFO_V4, $0) }
    }
    return info.ri_phys_footprint / 1024
}

/// The first round fills what stays for good.
func rounds(_ name: String, _ times: Int, _ use: () throws -> Void) rethrows {
    for round in 0...6 {
        for _ in 0..<times { try autoreleasepool(invoking: use) }
        print(name, round, memory(), "KB")
    }
}

func leaks(_ part: String) throws {
    let engine = try InflectHandle(dataDir: folder)
    let listener = Listener()
    engine.setObserver(observer: listener)
    let settings = engine.settings()
    switch part {
    // Each one waits for the disk.
    case "saves": try rounds(part, 60) { try engine.updateSettings(settings: settings) }
    case "engines":
        try rounds(part, 8) {
            let another = try InflectHandle(dataDir: folder)
            another.setObserver(observer: listener)
            _ = another.status()
        }
    default:
        try rounds(part, 500) {
            _ = engine.settings()
            _ = try engine.queryHistory(query: everything)
            _ = sharedCopy()
            _ = engine.status()
            _ = try? engine.getSetting(id: "nobody")
            let desk = FfiHelperDesk(servers: [], told: [])
            _ = desk.view(choice: settings.helper, screen: FfiHelperScreen(free: true, barFree: true, away: false, menuOpen: false, idleMs: 0), now: now)
        }
    }
    try engine.shutdown()
}

/// What a whole dictation takes without an app around the engine.
final class Ends: FfiEngineObserver, @unchecked Sendable {
    private let lock = NSLock()
    private var last: FfiHistoryEntry?
    let one = DispatchSemaphore(value: 0)
    var entry: FfiHistoryEntry? { lock.withLock { last } }

    func onDictationFinished(entry: FfiHistoryEntry) { lock.withLock { last = entry }; one.signal() }
    func onError(error: FfiError) { print("error", error); lock.withLock { last = nil }; one.signal() }
    func onStatusChanged(status: FfiEngineStatus) {}
    func onAudioLevel(level: FfiAudioLevel) {}
    func onPartialText(text: String) {}
    func onDictationSaved(entry: FfiHistoryEntry) {}
    func onDictationUnsaved(entry: FfiHistoryEntry) {}
    func onTalkStarted() {}
    func onTalk(words: String) {}
    func onChatStarted() {}
    func onChatEnded(answersTheRest: Bool) {}
    func onEscape() {}
    func onStyleChosen(choice: FfiStyleChoice) {}
    func onWordLearned(word: FfiLearnedWord) {}
    func onDownloadProgress(progress: FfiDownloadProgress) {}
}

func dictations(_ count: Int, _ seconds: Double) throws {
    let begun = ContinuousClock.now
    // INFLECT_HOME and INFLECT_MODELS_DIR say where, so that the models can lie elsewhere.
    let engine = try InflectHandle(dataDir: nil)
    print("open_ms", (ContinuousClock.now - begun) / .milliseconds(1))
    let ends = Ends()
    engine.setObserver(observer: ends)
    var settings = engine.settings()
    (settings.paste.pasteAtCursor, settings.paste.restoreClipboard) = (false, false)
    settings.warm.unloadAfterIdleSecs = nil
    settings.speechModel = "cohere-transcribe-2.0-nano"
    try engine.updateSettings(settings: settings)
    print("before", memory(), "KB")
    var times: [Int] = [], texts: [String: Int] = [:]
    for turn in 1...count {
        try engine.beginDictation(trigger: .hold)
        Thread.sleep(forTimeInterval: seconds)
        try engine.endDictation()
        guard ends.one.wait(timeout: .now() + 40) == .success, let entry = ends.entry else { print("FAIL dictation", turn); exit(1) }
        texts[entry.finalText, default: 0] += 1
        // The first one waits for the model.
        if turn > 1, let time = entry.timings.releaseToInsertMs { times.append(Int(time)) }
        if turn == 1 || turn % 25 == 0 || turn == count { print("after", turn, memory(), "KB") }
    }
    times.sort()
    print("release_to_text_ms n", times.count, "middle", times[times.count / 2], "p95", times[times.count * 95 / 100], "range", times[0], times[times.count - 1])
    for (text, times) in texts.sorted(by: { $0.value > $1.value }) { print(times, "times", text) }
    try engine.shutdown()
}

let everything = FfiHistoryQuery(search: nil, modeId: nil, limit: nil, offset: nil, beforeId: nil)
switch what {
case "calls", "saves", "engines": try leaks(what)
case "dictate": try dictations(Int(CommandLine.arguments[3])!, Double(CommandLine.arguments[4])!)
case "write":
    let engine = try InflectHandle(dataDir: folder)
    say("createMode", try engine.createMode(mode: own))
    say("createVocab", try engine.createVocab(entry: FfiVocabEntry(id: "", term: "Wrenfeld", heardAs: ["wren field", "ren feld"], source: .manual, enabled: true, hits: 0)))
    var settings = pickMode(settings: engine.settings(), pick: .mode(id: "notes"))
    settings.providers = [
        FfiProviderConfig(id: "claude", name: "Claude", kind: .anthropic(model: "claude-haiku-4-5", keyRef: "provider.claude")),
        FfiProviderConfig(id: "mine", name: "Mine", kind: .openAiCompatible(baseUrl: "http://127.0.0.1:9/v1", model: "m", keyRef: nil)),
        FfiProviderConfig(id: "local2", name: "Local", kind: .localLlama(modelId: "qwen")),
    ]
    settings.appStyles.rules.append(FfiStyleRule(id: "app:com.example.a", name: "Ä", style: .prompt, enabled: true, apps: ["com.example.a"], sites: [], builtIn: false))
    settings.hotkey = FfiHotkeyBinding(modifiers: [.control, .option], key: "Space")
    (settings.spokenLanguage, settings.helper.told, settings.updates.channel) = ("de", [FfiHelperTold(key: .max, at: now, again: now + 1, own: true)], .nightly)
    say("updateSettings", try engine.updateSettings(settings: settings))
    say("learnFromCorrection", try engine.learnFromCorrection(historyId: "h1", editedText: "Please ask Wrenfeld about the lamp."))
    try engine.shutdown()
case "read":
    let engine = try InflectHandle(dataDir: folder)
    say("settings", engine.settings())
    say("listVocab", try engine.listVocab())
    say("queryHistory", try engine.queryHistory(query: everything))
    say("installedModels", try engine.installedModels())
    try engine.shutdown()
case "traps":
    // Every call by itself: `core.sh` names one after the other.
    say("words", learnedWord(term: "Fable"))
    // `open` and the first `settings` refuse.
    guard let engine = try? InflectHandle(dataDir: folder) else { print("no engine"); break }
    engine.setObserver(observer: Listener())
    say("settings", engine.settings().modes.count)
    say("updateSettings", try engine.updateSettings(settings: engine.settings()))
    say("status", engine.status())
    say("stop", try engine.stop())
    say("listVocab", try engine.listVocab())
    say("answer", engine.answer(id: 1, system: "", user: "", window: false, desk: asking(), parts: Parts()))
    say("coreVersion", coreVersion())
    let desk = FfiHelperDesk(servers: [], told: [])
    say("known", desk.known())
    say("retry", desk.retry().isEmpty)
    say("shutdown", try engine.shutdown())
default:
    words()
    update()
    desk()
    let handle = try InflectHandle(dataDir: folder)
    let listener = Listener()
    handle.setObserver(observer: listener)
    engine(handle, listener)
    handle.setObserver(observer: nil)
    gone(handle)
    print("news", listener.news.map(plain).joined(separator: "\n     "))
}
