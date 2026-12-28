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
    static let answering = presets.filter { $0.id == .chatgpt } + services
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
        case .works: CoreCopy.serviceTestPassed
        case .badKey: CoreCopy.serviceBadKey
        case .wrongModel: CoreCopy.serviceWrongModel
        case .unreachable: CoreCopy.serviceUnreachable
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
            ChatGptRow()
            ForEach(connected) { service in
                Rule()
                SettingRow(service.rawValue, help: store.usage(of: service.id)) {
                    Button(CoreCopy.serviceManage) { sheet = service }.accessibilityLabel("\(CoreCopy.serviceManage) \(service.rawValue)")
                }
            }
            let available = services.filter { $0.1 == nil }.map(\.0)
            if !available.isEmpty {
                Rule()
                let label = connected.isEmpty && !chatgpt ? CoreCopy.serviceConnectOne : CoreCopy.serviceConnectAnother
                SettingRow(label) {
                    MenuButton(label, value: CoreCopy.serviceChoose) {
                        ForEach(available) { service in
                            Button(service.rawValue) { sheet = service }
                        }
                    }
                }
            }
        }
        .motion(connected)
        .sheet(item: $sheet) { ServiceSheet(preset: $0, saved: store.service($0)) }
    }
}

extension Store {
    func usage(of service: ProviderId) -> String {
        let modes = settings.modes.filter { $0.polish == .llm(service) }.map(\.name)
        return serviceUsage(modes: modes, fixesSlips: settings.fixSlips == service)
    }
}

struct ConnectedAccount: View {
    var email: String?

    var body: some View {
        HStack(spacing: Space.small) {
            Image(systemName: "checkmark.circle").foregroundStyle(Onset.success)
            Text(CoreCopy.serviceConnected).font(Type.control)
            if let email { Text(email).muted().lineLimit(1).truncationMode(.middle).help(email) }
        }
    }
}

struct SlipExample: View {
    var body: some View {
        Grid(alignment: .leading, horizontalSpacing: Space.row, verticalSpacing: Space.small) {
            GridRow {
                Text(CoreCopy.fixSlipsSay).muted()
                Text(CoreCopy.fixSlipsSpoken).foregroundStyle(Onset.secondary)
            }
            GridRow {
                Text(CoreCopy.fixSlipsType).muted()
                Text(CoreCopy.fixSlipsWritten).font(Type.label)
            }
        }.cardRow()
    }
}

/// One provider at a time. The switch writes the same choice as Settings > General.
struct ServiceSlips: View {
    @Environment(Store.self) private var store
    let service: ProviderConfig
    var paused = false

    private var selected: Bool { store.settings.fixSlips == service.id }
    private var consent: String {
        let other = selected ? nil : store.settings.providers.first { $0.id == store.settings.fixSlips }
        let text = fixSlipsConsent(name: service.name, replaces: other?.name)
        return service.id == .chatgpt ? "\(text) \(CoreCopy.chatgptSlipsCost)" : text
    }

    var body: some View {
        let label = SettingMeta.label("fix_slips")
        let help = consent
        let value = selected ? (paused ? CoreCopy.fixSlipsPaused : CoreCopy.fixSlipsOn) : CoreCopy.fixSlipsOff
        Card {
            VStack(alignment: .leading, spacing: Space.small) {
                HStack(spacing: Space.small) {
                    Text(label).font(Type.label)
                    Spacer()
                    Text(value).foregroundStyle(selected && !paused ? Onset.text : Onset.secondary)
                    Toggle(label, isOn: Binding(get: { selected }, set: { on in
                        store.update { $0.fixSlips = on ? service.id : nil }
                    }))
                    .labelsHidden().accessibilityIdentifier("fix_slips")
                    .accessibilityHint(help)
                    .disabled(paused && !selected)
                }
                Text(help).muted().fixedSize(horizontal: false, vertical: true)
            }.cardRow()
            Rule()
            SlipExample()
        }
    }
}

/// Asks a service whether it answers, and says what came back. A row of a card.
struct ConnectionTest: View {
    @Environment(Store.self) private var store
    var title = CoreCopy.serviceTestName
    let idle: String
    var blocked = false
    @State var result: ConnectionVerdict?
    let ask: (any EngineClient) async throws -> ConnectionVerdict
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
            Button(testing ? CoreCopy.serviceTesting : CoreCopy.serviceTest) { Task { await test() } }
                .disabled(testing || blocked).accessibilityLabel(title)
        }.cardRow()
    }

    private func test() async {
        testing = true
        message = nil
        result = nil
        defer { testing = false }
        do { result = try await ask(store.engine) }
        catch { message = error.userMessage }
    }
}

/// The key of a service. An empty one `keeps` the key there is.
struct KeyField: View {
    @Binding var key: String
    let keeps: Bool
    @State private var reveal = false

    var body: some View {
        HStack {
            let prompt = Text(keeps ? CoreCopy.serviceKeepKey : "").foregroundColor(Onset.muted)
            if reveal { TextField(CoreCopy.serviceKey, text: $key, prompt: prompt).accessibilityLabel(CoreCopy.serviceKey) }
            else { SecureField(CoreCopy.serviceKey, text: $key, prompt: prompt).accessibilityLabel(CoreCopy.serviceKey) }
            Button(reveal ? "Hide key" : "Show key", systemImage: reveal ? "eye.slash" : "eye") {
                reveal.toggle()
            }.buttonStyle(.icon).fieldEnd().help(reveal ? "Hide key" : "Show key")
        }.field().labeled(CoreCopy.serviceKey, group: true)
            // The next key starts hidden.
            .onChange(of: key.isEmpty) { if key.isEmpty { reveal = false } }
    }
}

/// The key and the model of a connected service.
struct ServiceSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let preset: ProviderPreset
    /// Opened to let the service answer questions, which it then does as soon as it is connected.
    private let answers: Bool
    private let example: ConnectionVerdict?
    @State private var endpoint: String
    @State private var model: String
    @State private var key = ""
    @State private var problem: String?
    @State private var disconnecting = false
    @State private var managing = false
    @State private var advanced = false
    /// An answer is about the settings it was asked with, so each change starts the test over.
    @State private var edition = 0

    init(preset: ProviderPreset, saved: ProviderConfig?, answers: Bool = false, example: ConnectionVerdict? = nil) {
        self.preset = preset
        self.answers = answers
        self.example = example
        _managing = State(initialValue: example != nil)
        let fields = Self.fields(preset, saved)
        _endpoint = State(initialValue: fields.endpoint)
        _model = State(initialValue: fields.model)
    }

    private static func fields(_ preset: ProviderPreset, _ saved: ProviderConfig?) -> (endpoint: String, model: String) {
        switch saved?.kind {
        case let .openAiCompatible(url, name, _): (url, name)
        case let .anthropic(name, _), let .gemini(name, _): (preset.endpoint, name)
        default: (preset.endpoint, preset.defaultModel)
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
        Group {
            if let saved, !managing {
                SheetPage(preset.rawValue) {
                    ConnectedAccount()
                    if answers { AnswersIntro(service: saved.name, connected: true) } else { ServiceSlips(service: saved) }
                } buttons: {
                    Button(CoreCopy.serviceSettings) { managing = true }.buttonStyle(.quiet).padding(.leading, -Space.gap)
                    Spacer()
                    Button("Done") { dismiss() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
                }.onExitCommand { dismiss() }
            } else {
                editor
            }
        }
        .motion(saved != nil)
        .motion(managing)
        .onChange(of: [key, endpoint, model]) {
            edition += 1
            if changed { problem = nil }
        }
        .confirmationDialog(serviceDisconnectQuestion(name: preset.rawValue), isPresented: $disconnecting) {
            Button(CoreCopy.serviceDisconnect, systemImage: "minus.circle", role: .destructive) {
                if store.perform({ try $0.deleteProvider(preset.id) }) { dismiss() }
            }
        } message: { Text(CoreCopy.serviceDisconnectAbout) }
    }

    private var editor: some View {
        SheetPage(preset.rawValue) {
            if answers { AnswersIntro(service: preset.rawValue) }
            if preset.local || preset == .custom {
                LineField(CoreCopy.serviceUrl, text: $endpoint).labeled(CoreCopy.serviceUrl)
            } else if saved == nil {
                Text(CoreCopy.serviceKeyAbout).muted().fixedSize(horizontal: false, vertical: true)
            }
            if !preset.local { KeyField(key: $key, keeps: saved?.keyRef != nil) }
            if saved != nil || preset.local || preset == .custom || preset.defaultModel.isEmpty {
                modelField
            } else {
                DisclosureGroup(CoreCopy.serviceAdvanced, isExpanded: $advanced) { modelField.padding(.top, Space.small) }
            }
            if saved != nil {
                Card {
                    ConnectionTest(idle: changed ? CoreCopy.serviceTestSaveFirst : CoreCopy.serviceTestAbout,
                                   blocked: changed, result: edition == 0 ? example : nil) { try await $0.testConnection(preset.id) }.id(edition)
                }
            }
            if let problem { Text(problem).foregroundStyle(Onset.danger) }
        } buttons: {
            if saved != nil {
                Button(CoreCopy.serviceDisconnect + "…", systemImage: "minus.circle", role: .destructive) { disconnecting = true }
                    .buttonStyle(.quiet).padding(.leading, -Space.gap)
            }
            Spacer()
            if changed {
                Button("Cancel") { cancel() }.keyboardShortcut(.cancelAction)
                Button(saved == nil ? CoreCopy.serviceConnect : "Save") { save() }
                    .buttonStyle(.main).keyboardShortcut(.defaultAction)
            } else {
                Button("Back") { cancel() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
            }
        }.onExitCommand { cancel() }
    }

    private var modelField: some View {
        LineField(CoreCopy.serviceModel, text: $model).labeled(CoreCopy.serviceModel)
    }

    private func cancel() {
        if saved == nil { dismiss() } else { managing = false }
        key = ""
        problem = nil
        (endpoint, model) = Self.fields(preset, saved)
    }

    private func save() {
        if model.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            advanced = true
            problem = CoreCopy.serviceNeedsModel
        } else if !preset.local && preset != .custom && saved?.keyRef == nil && key.isEmpty {
            problem = CoreCopy.serviceNeedsKey
        } else if (preset == .custom || preset.local) && URL(string: endpoint)?.host == nil {
            problem = CoreCopy.serviceNeedsUrl
        } else if store.perform({ engine in
            if !key.isEmpty, let ref = config.keyRef { try engine.saveAPIKey(key, for: ref) }
            if saved == nil { try engine.createProvider(config) } else { try engine.updateProvider(config) }
        }) {
            if answers { store.update { $0.helper.answers = preset.id } }
            key = ""
            problem = nil
            managing = false
        }
    }
}

extension Store {
    func service(_ preset: ProviderPreset) -> ProviderConfig? { settings.providers.first { $0.id == preset.id } }
}
