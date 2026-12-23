import SwiftUI
import InflectCore

struct ProviderPreset: Hashable, Identifiable {
    let id: ProviderId
    let rawValue: String
    var endpoint = ""
    var defaultModel = ""
    var local = false
    var service = FfiProviderProtocol.openAiCompatible

    static let custom = ProviderPreset(id: "custom", rawValue: "OpenAI-compatible",
                                       endpoint: "http://localhost:1234/v1", defaultModel: "local-model")
    static let presets = providerPresets().map {
        ProviderPreset(id: ProviderId($0.id), rawValue: $0.name, endpoint: $0.baseUrl, defaultModel: $0.defaultModel,
                       local: !$0.requiresApiKey, service: $0.protocol)
    }
    static let openai = presets.first { $0.id == "openai" } ?? custom
    static let services = presets.filter(\.local) + presets.filter { !$0.local } + [custom]
}

extension ProviderConfig {
    var keyRef: SecretRef? {
        switch kind {
        case .localLlama: nil
        case let .anthropic(_, ref), let .gemini(_, ref): ref
        case let .openAiCompatible(_, _, ref): ref
        }
    }
}

extension ConnectionVerdict {
    var title: String {
        switch self {
        case .works: "Test passed"
        case .badKey: "Bad API key"
        case .wrongModel: "Wrong model"
        case .unreachable: "Unreachable"
        }
    }
    var detail: String? {
        switch self {
        case .works: nil
        case let .badKey(detail), let .wrongModel(detail), let .unreachable(detail): detail
        }
    }
}

/// The model on this Mac that rewrites: what it is for, whether it is there, and which one is used.
struct LanguageModelSettings: View {
    @Environment(Store.self) private var store

    var body: some View {
        let installed = store.languageModels
        VStack(alignment: .leading, spacing: Space.gap) {
            Text(CoreCopy.languageModelAbout).font(Type.body).foregroundStyle(Onset.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if installed.isEmpty {
                Label(CoreCopy.languageModelNotInstalled, systemImage: "exclamationmark.circle").font(Type.control)
                Text(CoreCopy.languageModelWithout).font(Type.body).muted().fixedSize(horizontal: false, vertical: true)
            }
        }.cardRow()
        if !installed.isEmpty {
            let chosen = installed.first { $0.id.value == choice }
            // As the engine picks one when none is chosen.
            let used = chosen ?? installed.first(where: \.recommended) ?? installed[0]
            Rule()
            SettingRow("Language model", help: "\(CoreCopy.languageModelInstalled): \(used.name)") {
                MenuButton("Language model", value: chosen?.name ?? "Automatic") {
                    Picker("Language model", selection: Binding(get: { choice }, set: { id in
                        _ = store.chooseLocalModel(id.isEmpty ? nil : ModelId(id))
                    })) {
                        Text("Automatic").tag("")
                        ForEach(installed) { item in Text(item.name).tag(item.id.value) }
                    }.pickerStyle(.inline)
                }
            }
            Rule()
            VStack(alignment: .leading, spacing: Space.small) { ConnectionTest(service: "local") }.cardRow()
        }
    }

    private var choice: String {
        if case let .localLlama(id) = store.settings.providers.first(where: { $0.id == "local" })?.kind { return id.value }
        return ""
    }
}

/// Asks a service whether it answers, and says what came back.
private struct ConnectionTest: View {
    @Environment(Store.self) private var store
    let service: ProviderId
    var blocked = false
    @State var result: ConnectionVerdict?
    @State private var testing = false
    @State private var message: String?

    var body: some View {
        Button(testing ? "Testing…" : "Test connection") { Task { await test() } }.disabled(testing || blocked)
        if let result {
            Label(result.title, systemImage: result == .works ? "checkmark.circle" : "exclamationmark.triangle")
                .foregroundStyle(result == .works ? Onset.success : Onset.danger)
            if let detail = result.detail { Text(detail).foregroundStyle(Onset.danger).textSelection(.enabled) }
        } else if let message { Text(message).muted() }
    }

    private func test() async {
        testing = true
        message = nil
        result = nil
        defer { testing = false }
        do { result = try await store.engine.testConnection(service) }
        catch { message = error.userMessage }
    }
}

/// The key and the model of a connected service.
struct ServiceSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let preset: ProviderPreset
    let saved: ProviderConfig?
    private let example: ConnectionVerdict?
    @State private var enabled: Bool
    @State private var endpoint: String
    @State private var model: String
    @State private var key: String
    @State private var reveal = false
    @State private var message: String?
    /// An answer is about the settings it was asked with, so each change starts the test over.
    @State private var edition = 0

    init(preset: ProviderPreset, saved: ProviderConfig?, example: ConnectionVerdict? = nil) {
        self.preset = preset
        self.saved = saved
        self.example = example
        _enabled = State(initialValue: saved != nil)
        _key = State(initialValue: example == nil || saved != nil ? "" : String(repeating: "x", count: 24))
        if case let .openAiCompatible(url, name, _) = saved?.kind {
            _endpoint = State(initialValue: url)
            _model = State(initialValue: name)
        } else {
            _endpoint = State(initialValue: preset.endpoint)
            switch saved?.kind {
            case let .anthropic(name, _), let .gemini(name, _): _model = State(initialValue: name)
            default: _model = State(initialValue: preset.defaultModel)
            }
        }
    }
    private var config: ProviderConfig {
        let ref = saved?.keyRef ?? SecretRef("provider." + preset.id.value)
        let kind: ProviderKind = switch preset.service {
        case .anthropic: .anthropic(model: model, key: ref)
        case .gemini: .gemini(model: model, key: ref)
        default: .openAiCompatible(baseUrl: endpoint, model: model, key: preset.local || (preset == .custom && key.isEmpty && saved?.keyRef == nil) ? nil : ref)
        }
        return ProviderConfig(id: preset.id, name: saved?.name ?? preset.rawValue, kind: kind)
    }
    private var hasChanges: Bool {
        enabled ? config != saved || !key.isEmpty : saved != nil
    }
    var body: some View {
        SheetPage(preset.rawValue, width: EditorSize.sheet) {
            Card {
                SettingRow("Use \(preset.rawValue)", help: enabled ? nil : "Turn it on and save to use it in Modes.") {
                    Toggle("Enable \(preset.rawValue)", isOn: $enabled)
                }
            }
            if preset.local || preset == .custom {
                LineField("Base URL", text: $endpoint).labeled("Base URL")
            }
            if !preset.local {
                HStack {
                    let prompt = Text(saved?.keyRef == nil ? "" : "Leave blank to keep existing key").foregroundColor(Onset.muted)
                    if reveal { TextField("API key", text: $key, prompt: prompt).accessibilityLabel("API key") }
                    else { SecureField("API key", text: $key, prompt: prompt).accessibilityLabel("API key") }
                    Button(reveal ? "Hide key" : "Show key", systemImage: reveal ? "eye.slash" : "eye") {
                        reveal.toggle()
                    }.labelStyle(.iconOnly).buttonStyle(.bare).muted()
                }.field().labeled("API key", group: true)
            }
            LineField("Model", text: $model).labeled("Model")
            Text("When a mode uses \(preset.rawValue), Onset sends the transcript to that service. Your audio stays on this Mac. \(serviceUsedFor(name: preset.rawValue))")
                .muted().fixedSize(horizontal: false, vertical: true)
            ConnectionTest(service: preset.id, blocked: !canTest, result: example).id(edition)
            if let message { Text(message).muted() }
            else if !canTest && enabled { Text("Save your changes before testing.").muted() }
        } buttons: {
            Spacer()
            Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            Button("Save") { save() }.buttonStyle(.main).keyboardShortcut(.defaultAction).disabled(!hasChanges)
        }
        .onChange(of: [key, endpoint, model, enabled.description]) {
            edition += 1
            if hasChanges { message = nil }
        }
    }
    private var canTest: Bool { enabled && !hasChanges && saved != nil }
    private func save() {
        if enabled && model.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            message = "Enter a model name."
            return
        }
        if enabled && !preset.local && preset != .custom && saved?.keyRef == nil && key.isEmpty {
            message = "Enter an API key before enabling this provider."
            return
        }
        if enabled && (preset == .custom || preset.local) && URL(string: endpoint)?.host == nil {
            message = "Enter a valid base URL."
            return
        }
        if store.perform({ engine in
            if enabled, !key.isEmpty, let ref = config.keyRef { try engine.saveAPIKey(key, for: ref) }
            if enabled {
                if saved == nil { try engine.createProvider(config) } else { try engine.updateProvider(config) }
            } else if saved != nil { try engine.deleteProvider(preset.id) }
        }) {
            key = ""
            reveal = false
            message = enabled ? "Saved. Choose this provider in Modes." : "Provider is off."
        }
    }
}
