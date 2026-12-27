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
    /// Those with an address or a key. ChatGPT has a row and a sheet of its own.
    static let services = presets.filter { $0.local && $0.service != .chatGpt } + presets.filter { !$0.local } + [custom]
}

extension ProviderConfig {
    var keyRef: SecretRef? {
        switch kind {
        case .localLlama: nil
        case let .anthropic(_, ref), let .gemini(_, ref), let .chatGpt(_, ref): ref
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
        case .notAvailable: CoreCopy.serviceNotAvailable
        }
    }
    var detail: String? {
        switch self {
        case .works: nil
        case let .badKey(detail), let .wrongModel(detail), let .unreachable(detail), let .notAvailable(detail): detail
        }
    }
}

/// The services that rewrite in place of the model on this Mac, and a way to connect another one.
struct ConnectedServices: View {
    @Environment(Store.self) private var store
    @State private var sheet: ProviderPreset?

    var body: some View {
        let services = ProviderPreset.services.map { ($0, store.service($0)) }
        let connected = services.filter { $0.1 != nil }.map(\.0)
        let chatgpt = store.settings.providers.contains { $0.id == .chatgpt }
        CardGroup(CoreCopy.modelsServices, about: modelsServicesAbout(connected: chatgpt || !connected.isEmpty)) {
            ChatGptRow(use: use(of: .chatgpt))
            Rule()
            ForEach(connected) { service in
                SettingRow(service.rawValue, help: use(of: service.id)) {
                    Button("Edit") { sheet = service }.accessibilityLabel("Edit \(service.rawValue)")
                }
                Rule()
            }
            SettingRow(connected.isEmpty ? "Connect a service" : "Connect another service") {
                MenuButton("Connect a service", value: "Choose service") {
                    ForEach(services.filter { $0.1 == nil }.map(\.0)) { service in
                        Button(service.rawValue) { sheet = service }
                    }
                }
            }
        }
        .motion(connected)
        .sheet(item: $sheet) { ServiceSheet(preset: $0, saved: store.service($0)) }
    }

    private func use(of service: ProviderId) -> String {
        let modes = store.settings.modes.filter { $0.polish == .llm(service) }.map(\.name)
        let fixes = store.settings.fixSlips == service ? "Fixes slips in every dictation." : nil
        let rewrites = modes.isEmpty ? nil : "Rewrites \(modes.formatted(.list(type: .and)))."
        let uses = [fixes, rewrites].compactMap(\.self)
        return uses.isEmpty ? "Not in use yet. Choose it for a mode in Modes." : uses.joined(separator: " ")
    }
}

/// Asks a service whether it answers, and says what came back. A row of a card.
struct ConnectionTest: View {
    @Environment(Store.self) private var store
    let service: ProviderId
    var title = "Test connection"
    let idle: String
    var blocked = false
    @State var result: ConnectionVerdict?
    @State private var testing = false
    @State private var message: String?

    var body: some View {
        HStack(spacing: Space.row) {
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(title).font(Type.label)
                Group {
                    if let result {
                        Label(result.title, systemImage: result == .works ? "checkmark.circle" : "exclamationmark.triangle")
                            .foregroundStyle(result == .works ? Onset.success : Onset.danger)
                        if let detail = result.detail { Text(detail).muted().textSelection(.enabled) }
                    } else { Text(message ?? idle).muted() }
                }.font(Type.body).fixedSize(horizontal: false, vertical: true)
            }.frame(maxWidth: .infinity, alignment: .leading)
            Button(testing ? "Testing…" : "Test") { Task { await test() } }
                .disabled(testing || blocked).accessibilityLabel(title)
        }.cardRow()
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
    private let example: ConnectionVerdict?
    @State private var endpoint: String
    @State private var model: String
    @State private var key = ""
    @State private var reveal = false
    @State private var problem: String?
    @State private var disconnecting = false
    /// An answer is about the settings it was asked with, so each change starts the test over.
    @State private var edition = 0

    init(preset: ProviderPreset, saved: ProviderConfig?, example: ConnectionVerdict? = nil) {
        self.preset = preset
        self.example = example
        switch saved?.kind {
        case let .openAiCompatible(url, name, _):
            _endpoint = State(initialValue: url)
            _model = State(initialValue: name)
        case let .anthropic(name, _), let .gemini(name, _):
            _endpoint = State(initialValue: preset.endpoint)
            _model = State(initialValue: name)
        default:
            _endpoint = State(initialValue: preset.endpoint)
            _model = State(initialValue: preset.defaultModel)
        }
    }

    private var saved: ProviderConfig? { store.service(preset) }
    private var config: ProviderConfig {
        let ref = saved?.keyRef ?? SecretRef("provider." + preset.id.value)
        let kind: ProviderKind = switch preset.service {
        case .anthropic: .anthropic(model: model, key: ref)
        case .gemini: .gemini(model: model, key: ref)
        default: .openAiCompatible(baseUrl: endpoint, model: model, key: preset.local || (preset == .custom && key.isEmpty && saved?.keyRef == nil) ? nil : ref)
        }
        return ProviderConfig(id: preset.id, name: saved?.name ?? preset.rawValue, kind: kind)
    }
    private var changed: Bool { config != saved || !key.isEmpty }

    var body: some View {
        SheetPage(preset.rawValue) {
            Text(serviceUsedFor(name: preset == .custom ? "this service" : preset.rawValue))
                .muted().fixedSize(horizontal: false, vertical: true)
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
                    }.buttonStyle(.icon).fieldEnd().help(reveal ? "Hide key" : "Show key")
                }.field().labeled("API key", group: true)
            }
            LineField("Model", text: $model).labeled("Model")
            if saved != nil {
                Card {
                    ConnectionTest(service: preset.id, idle: changed ? "Save your changes before testing." : "Checks the address, the key and the model.",
                                   blocked: changed, result: example).id(edition)
                }
            }
            if let problem { Text(problem).foregroundStyle(Onset.danger) }
        } buttons: {
            if saved != nil {
                Button("Disconnect…", role: .destructive) { disconnecting = true }.buttonStyle(.quiet).padding(.leading, -Space.gap)
            }
            Spacer()
            Button(saved == nil ? "Cancel" : "Done") { dismiss() }.keyboardShortcut(.cancelAction)
            Button(saved == nil ? "Connect" : "Save") { save() }.buttonStyle(.main).keyboardShortcut(.defaultAction).disabled(!changed)
        }
        .motion(saved != nil)
        .onChange(of: [key, endpoint, model]) {
            edition += 1
            if changed { problem = nil }
        }
        .confirmationDialog("Disconnect \(preset.rawValue)?", isPresented: $disconnecting) {
            Button("Disconnect", role: .destructive) {
                if store.perform({ try $0.deleteProvider(preset.id) }) { dismiss() }
            }
        } message: { Text("Modes that use it go back to word rules.") }
    }

    private func save() {
        if model.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            problem = "Enter a model name."
        } else if !preset.local && preset != .custom && saved?.keyRef == nil && key.isEmpty {
            problem = "Enter an API key to connect."
        } else if (preset == .custom || preset.local) && URL(string: endpoint)?.host == nil {
            problem = "Enter a valid base URL."
        } else if store.perform({ engine in
            if !key.isEmpty, let ref = config.keyRef { try engine.saveAPIKey(key, for: ref) }
            if saved == nil { try engine.createProvider(config) } else { try engine.updateProvider(config) }
        }) {
            key = ""
            reveal = false
            problem = nil
        }
    }
}

extension Store {
    func service(_ preset: ProviderPreset) -> ProviderConfig? { settings.providers.first { $0.id == preset.id } }
}
