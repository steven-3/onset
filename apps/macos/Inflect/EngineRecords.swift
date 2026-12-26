import Foundation
import InflectCore

extension Settings {
    init(_ value: FfiSettings) {
        hotkey = value.hotkey
        activation = value.activation
        micDevice = value.micDevice
        speechModel = value.speechModel.map { ModelId($0) }
        spokenLanguage = value.spokenLanguage
        mode = ModeId(value.mode)
        modeForOtherApps = value.modeForOtherApps.map { ModeId($0) }
        modes = value.modes.map(Mode.init)
        providers = value.providers.map(ProviderConfig.init)
        paste = PasteBehavior(pasteAtCursor: value.paste.pasteAtCursor, restoreClipboard: value.paste.restoreClipboard)
        warm = WarmPolicy(unloadAfterIdleSecs: value.warm.unloadAfterIdleSecs, prerollMs: value.warm.prerollMs)
        history = HistoryPolicy(enabled: value.history.enabled, maxEntries: value.history.maxEntries,
                                retentionDays: value.history.retentionDays)
        sounds = value.sounds
        launchAtLogin = value.launchAtLogin
        learnFromEdits = value.learnFromEdits
        smartFormatting = value.smartFormatting
        readScreen = value.readScreen
        appStyles = value.appStyles
        liveWords = value.liveWords
        ownVoice = value.ownVoice
        updates = value.updates
    }

    // The core also owns fields without a UI, including the LLM timeout.
    func apply(to value: inout FfiSettings) {
        value.hotkey = hotkey
        value.activation = activation
        value.micDevice = micDevice
        value.speechModel = speechModel?.value
        value.spokenLanguage = spokenLanguage
        value.mode = mode.value
        value.modeForOtherApps = modeForOtherApps?.value
        value.providers = providers.map(\.record)
        value.paste = FfiPasteBehavior(pasteAtCursor: paste.pasteAtCursor, restoreClipboard: paste.restoreClipboard)
        value.warm = FfiWarmPolicy(unloadAfterIdleSecs: warm.unloadAfterIdleSecs, prerollMs: warm.prerollMs)
        value.history = FfiHistoryPolicy(enabled: history.enabled, maxEntries: history.maxEntries, retentionDays: history.retentionDays)
        value.sounds = sounds
        value.launchAtLogin = launchAtLogin
        value.learnFromEdits = learnFromEdits
        value.smartFormatting = smartFormatting
        value.readScreen = readScreen
        value.appStyles = appStyles
        value.liveWords = liveWords
        value.ownVoice = ownVoice
        value.updates = updates
    }

    private static let start = defaultSettings()
    /// For the questions the core answers from settings alone.
    var record: FfiSettings {
        var value = Self.start
        apply(to: &value)
        value.modes = modes.map(\.record)
        return value
    }
}

extension Mode {
    init(_ value: FfiMode) {
        id = ModeId(value.id)
        name = value.name
        kind = value.kind
        if case let .llm(provider) = value.polish { polish = .llm(ProviderId(provider)) }
    }
    var record: FfiMode {
        let backend: FfiPolishBackend = if case .llm(let id) = polish { .llm(providerId: id.value) } else { .rules }
        return FfiMode(id: id.value, name: name, kind: kind, polish: backend)
    }
}

extension ProviderConfig {
    init(_ value: FfiProviderConfig) {
        id = ProviderId(value.id)
        name = value.name
        kind = switch value.kind {
        case let .localLlama(model): .localLlama(model: ModelId(model))
        case let .openAiCompatible(url, model, key):
            .openAiCompatible(baseUrl: url, model: model, key: key.map { SecretRef($0) })
        case let .anthropic(model, key): .anthropic(model: model, key: SecretRef(key))
        case let .gemini(model, key): .gemini(model: model, key: SecretRef(key))
        }
    }
    var record: FfiProviderConfig {
        let backend: FfiProviderKind = switch kind {
        case let .localLlama(model): .localLlama(modelId: model.value)
        case let .openAiCompatible(url, model, key): .openAiCompatible(baseUrl: url, model: model, keyRef: key?.value)
        case let .anthropic(model, key): .anthropic(model: model, keyRef: key.value)
        case let .gemini(model, key): .gemini(model: model, keyRef: key.value)
        }
        return FfiProviderConfig(id: id.value, name: name, kind: backend)
    }
}

extension VocabEntry {
    init(_ value: FfiVocabEntry) {
        self.init(id: VocabId(value.id), term: value.term, heardAs: value.heardAs,
                  source: value.source == .manual ? .manual : .learned, enabled: value.enabled, hits: value.hits)
    }
    var record: FfiVocabEntry {
        FfiVocabEntry(id: id.value, term: term, heardAs: heardAs, source: source == .manual ? .manual : .learned,
                      enabled: enabled, hits: hits)
    }
}

extension HistoryEntry {
    init(_ value: FfiHistoryEntry) {
        let times = value.timings
        let app = value.app.map {
            AppContext(bundleId: $0.bundleId, appName: $0.appName, windowTitle: $0.windowTitle, isSecureField: $0.isSecureField)
        }
        self.init(id: HistoryId(value.id), createdAt: value.createdAt, rawText: value.rawText, finalText: value.finalText,
                  mode: ModeId(value.modeId), model: ModelId(value.modelId), app: app, audioMs: value.audioMs,
                  timings: Timings(keyDownToFirstSampleMs: times.keyDownToFirstSampleMs, sttMs: times.sttMs,
                                   polishMs: times.polishMs, deliverMs: times.deliverMs, releaseToInsertMs: times.releaseToInsertMs),
                  status: HistoryStatus(value.status), sensitive: value.sensitive, blockedBy: value.blockedBy, style: value.style,
                  rewrite: value.rewrite)
    }
}

extension HistoryStatus {
    init(_ value: FfiHistoryStatus) {
        switch value {
        case .delivered: self = .delivered
        case .notPasted(.secureField): self = .notPasted(.secureField)
        case .notPasted(.deliveryFailed): self = .notPasted(.deliveryFailed)
        case .cancelled: self = .cancelled
        }
    }
}

extension ModelSpec {
    init(_ value: FfiModelSpec) {
        self.init(id: ModelId(value.id), kind: ModelKind(value.kind), name: value.name,
                  source: value.source, sha256: value.sha256, sizeBytes: value.sizeBytes, license: value.license,
                  languages: value.languages, description: value.description, recommended: value.recommended,
                  benchmarks: value.benchmarks, capabilities: value.capabilities)
    }
    var record: FfiModelSpec {
        FfiModelSpec(id: id.value, kind: kind.record, name: name, source: source,
                     sha256: sha256, sizeBytes: sizeBytes, license: license, languages: languages,
                     capabilities: capabilities, description: description, recommended: recommended, benchmarks: benchmarks)
    }
}

extension InstalledModel {
    var record: FfiInstalledModel {
        FfiInstalledModel(spec: spec.record, path: path, sizeBytes: sizeBytes, sha256: sha256, installedAt: installedAt)
    }
}

extension PermissionKind {
    nonisolated init(_ kind: FfiPermissionKind) {
        self = switch kind {
        case .microphone: .microphone
        case .accessibility: .accessibility
        case .inputMonitoring: .inputMonitoring
        }
    }
    var record: FfiPermissionKind {
        switch self {
        case .microphone: .microphone
        case .accessibility: .accessibility
        case .inputMonitoring: .inputMonitoring
        }
    }
}

extension EngineStatus {
    init(_ value: FfiEngineStatus) {
        self = switch value {
        case let .needsPermission(kind): .needsPermission(PermissionKind(kind))
        case .noModel: .noModel
        case let .loadingModel(id): .loadingModel(ModelId(id))
        case .ready: .ready
        case let .recording(trigger): .recording(trigger)
        case .transcribing: .transcribing
        case .polishing: .polishing
        case .delivering: .delivering
        }
    }
}

extension HotkeyState {
    init(_ value: FfiHotkeyState) {
        self = switch value {
        case .notStarted: .notStarted
        case let .active(tapKind): .active(tapKind)
        case let .failed(reason): .failed(reason)
        }
    }
}

extension LastDelivery {
    init(_ value: FfiLastDelivery) {
        self = switch value {
        case .pasted: .pasted
        case let .clipboard(reason): .clipboard(reason: reason)
        case let .failed(reason): .failed(reason: reason)
        case .none: .none
        }
    }
}

extension LastDictation {
    init(_ value: FfiLastDictation) {
        self.init(
            atMs: value.atMs,
            outcome: value.outcome,
            audioMs: value.audioMs,
            sttMs: value.sttMs,
            polishMs: value.polishMs,
            deliverMs: value.deliverMs,
            releaseToInsertMs: value.releaseToInsertMs,
            charCount: value.charCount,
            delivery: LastDelivery(value.delivery),
            errorReason: value.errorReason
        )
    }
}

extension DiagnosticsSnapshot {
    init(_ value: FfiDiagnosticsSnapshot) {
        self.init(
            process: value.process,
            microphone: value.microphone,
            accessibilityTrusted: value.accessibilityTrusted,
            listenEventAccess: value.listenEventAccess,
            postEventAccess: value.postEventAccess,
            secureKeyboardInput: value.secureKeyboardInput,
            hotkey: HotkeyState(value.hotkey),
            tapReceivedEvent: value.tapReceivedEvent,
            tapReenableCount: value.tapReenableCount,
            speechModel: value.speechModel.map { ModelId($0) },
            speechModelLoaded: value.speechModelLoaded,
            lastDictation: value.lastDictation.map(LastDictation.init)
        )
    }
}

struct EngineFailure: LocalizedError {
    let message: String
    nonisolated var errorDescription: String? { message }
}

extension Error {
    nonisolated var userMessage: String {
        guard let error = self as? FfiError else { return localizedDescription }
        switch error {
        case .NoModel: return "Choose an installed model. Files copied into the models folder are managed in Finder."
        case .Permission(let kind): return "Allow \(PermissionKind(kind).rawValue) in System Settings."
        case let .Audio(message), let .Stt(message), let .Llm(message), let .Deliver(message),
             let .Io(message), let .Network(message), let .NotImplemented(message), let .Internal(message): return message
        }
    }
}
