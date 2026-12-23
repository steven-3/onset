import SwiftUI
import InflectCore

struct ProviderPreset: Hashable {
    let id: ProviderId
    let rawValue: String
    var endpoint = ""
    var defaultModel = ""
    var local = false
    var service = FfiProviderProtocol.openAiCompatible

    static let builtin = ProviderPreset(id: "local", rawValue: "Built-in", local: true)
    static let custom = ProviderPreset(id: "custom", rawValue: "OpenAI-compatible",
                                       endpoint: "http://localhost:1234/v1", defaultModel: "local-model")
    static let presets = providerPresets().map {
        ProviderPreset(id: ProviderId($0.id), rawValue: $0.name, endpoint: $0.baseUrl, defaultModel: $0.defaultModel,
                       local: !$0.requiresApiKey, service: $0.protocol)
    }
    static let openai = presets.first { $0.id == "openai" } ?? custom
    static let allCases = [builtin] + presets.filter(\.local) + presets.filter { !$0.local } + [custom]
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

struct ProvidersPage: View {
    @Environment(Store.self) private var store
    @State var preset = ProviderPreset.builtin
    var example: ConnectionVerdict? = nil
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PageHeader(title: "Providers") {
                Label("Speech stays on this Mac", systemImage: "lock").muted()
                if let mode = store.settings.modes.first(where: { $0.id == store.settings.mode }),
                   case .llm(let id) = mode.polish, id != "local" || !store.languageModels.isEmpty {
                    let use = "\(mode.name) uses \(store.settings.providers.first { $0.id == id }?.name ?? "Built-in")"
                    Text(use).oneLine(use).pill()
                }
            }
            Text("Choose what rewrites your words in Prompt, Professional and your own modes.").font(Type.label).foregroundStyle(Onset.secondary).padding(.top, Space.menu)
            ScrollView {
                HStack(alignment: .top, spacing: WorkspaceSize.providerGap) {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(ProviderPreset.allCases.filter { !store.engine.isDemo || !["cerebras", "together"].contains($0.id.value) }, id: \.self) { item in
                            if item == .builtin || item == .openai {
                                Text(item == .builtin ? "On this Mac" : "Other providers")
                                    .captionLabel().frame(height: Space.page)
                            }
                            Button {
                                preset = item
                            } label: {
                                HStack {
                                    Text(item.rawValue).font(.system(size: TypeSize.label, weight: item == preset ? .semibold : .regular))
                                    Spacer()
                                    if item == .builtin ? !store.languageModels.isEmpty : store.settings.providers.contains(where: { $0.id == item.id }) {
                                        Image(systemName: "checkmark").foregroundStyle(Onset.secondary)
                                    }
                                }.padding(.horizontal, Space.gap).frame(height: Space.page).contentShape(Rectangle())
                                    .selectionFill(item == preset)
                            }.buttonStyle(QuietButton()).padding(.bottom, Space.bar).accessibilityAddTraits(item == preset ? .isSelected : [])
                        }
                    }.frame(width: WorkspaceSize.provider)
                    Onset.divider.frame(width: Space.hairline)
                    ProviderForm(preset: preset, saved: store.settings.providers.first { $0.id == preset.id },
                                 example: example).id(preset)
                }.padding(.bottom, Space.menu)
            }.scrollerInMargin().padding(.top, Space.section)
        }
    }
}

private struct ProviderForm: View {
    @Environment(Store.self) private var store
    let preset: ProviderPreset
    let saved: ProviderConfig?
    @State private var enabled: Bool
    @State private var endpoint: String
    @State private var model: String
    @State private var key: String
    @State private var reveal = false
    @State private var testing = false
    @State private var result: ConnectionVerdict?
    @State private var message: String?

    init(preset: ProviderPreset, saved: ProviderConfig?, example: ConnectionVerdict?) {
        self.preset = preset
        self.saved = saved
        _enabled = State(initialValue: saved != nil)
        _key = State(initialValue: example == nil || saved != nil ? "" : String(repeating: "x", count: 24))
        _result = State(initialValue: example)
        if case let .openAiCompatible(url, name, _) = saved?.kind {
            _endpoint = State(initialValue: url)
            _model = State(initialValue: name)
        } else {
            _endpoint = State(initialValue: preset.endpoint)
            switch saved?.kind {
            case let .anthropic(name, _), let .gemini(name, _): _model = State(initialValue: name)
            case let .localLlama(id): _model = State(initialValue: id.value)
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
        VStack(alignment: .leading, spacing: Space.row) {
            HStack {
                Text(preset.rawValue).font(Type.section)
                Spacer()
                if preset != .builtin {
                    Toggle("Enable \(preset.rawValue)", isOn: $enabled).labelsHidden().toggleStyle(SwitchControl()).accessibilityLabel("Enable \(preset.rawValue)")
                }
            }.frame(height: LayoutSize.target)
            Rule()
            if preset == .builtin {
                Text(CoreCopy.languageModelAbout).lineSpacing(Space.bar).fixedSize(horizontal: false, vertical: true)
                let installed = store.languageModels
                if installed.isEmpty {
                    VStack(alignment: .leading, spacing: Space.gap) {
                        Label(CoreCopy.languageModelNotInstalled, systemImage: "exclamationmark.circle").fontWeight(.semibold)
                        LanguageModelMissing()
                    }.frame(maxWidth: .infinity, alignment: .leading).padding(Space.row).card()
                    Button("See all language models") { store.modelKind = .llm; store.section = .models }.link()
                } else {
                    // As the engine picks one when none is chosen.
                    if let used = installed.first(where: { $0.id.value == model }) ?? installed.first(where: \.recommended) ?? installed.first {
                        Label("\(CoreCopy.languageModelInstalled): \(used.name)", systemImage: "checkmark.circle").fontWeight(.semibold)
                    }
                    Picker("Language model", selection: Binding(get: { model }, set: chooseModel)) {
                        Text("Automatic").tag("")
                        ForEach(installed) { item in Text(item.name).tag(item.id.value) }
                    }
                    connectionTest
                }
                Button("Edit modes") { store.section = .modes }.link()
            } else {
                if preset.local || preset == .custom {
                    TextField("Base URL", text: $endpoint).field().labeled("Base URL")
                }
                if !preset.local {
                    HStack {
                        let prompt = saved?.keyRef == nil ? "API key" : "Leave blank to keep existing key"
                        if reveal { TextField(prompt, text: $key).accessibilityLabel("API key") }
                        else { SecureField(prompt, text: $key).accessibilityLabel("API key") }
                        Button(reveal ? "Hide key" : "Show key", systemImage: reveal ? "eye.slash" : "eye") {
                            reveal.toggle()
                        }.labelStyle(.iconOnly).buttonStyle(QuietButton()).muted()
                    }.field().labeled("API key", group: true)
                }
                TextField("Model", text: $model).field().font(Type.body).labeled("Model")
                if !enabled && result == nil && message == nil {
                    Text("Turn on \(preset.rawValue) and save to use it in Modes.").muted()
                }
                Rule()
                HStack(alignment: .top, spacing: Space.inset) {
                    Image(systemName: "lock").accessibilityHidden(true)
                    Text("When a mode uses \(preset.rawValue), Onset sends the transcript to that service. Your audio stays on this Mac.")
                        .lineSpacing(Space.bar).fixedSize(horizontal: false, vertical: true)
                }.muted()
                Text(serviceUsedFor(name: preset.rawValue)).muted().fixedSize(horizontal: false, vertical: true)
                connectionTest
            }
        }.frame(maxWidth: .infinity, alignment: .leading)
        .onChange(of: key) {
            result = nil
            if !key.isEmpty { message = nil }
        }
        .onChange(of: endpoint) { result = nil; message = nil }
        .onChange(of: model) { result = nil; message = nil }
        .onChange(of: enabled) { result = nil; message = nil }
    }
    private var canTest: Bool {
        preset == .builtin || (enabled && !hasChanges && saved != nil)
    }
    @ViewBuilder private var connectionTest: some View {
        HStack {
            Button(testing ? "Testing…" : "Test connection") { Task { await test() } }
                .disabled(testing || !canTest).buttonStyle(ActionButton())
            Spacer()
            if preset != .builtin {
                Button { save() } label: { Text("Save").frame(minWidth: LayoutSize.key) }
                    .action().keyboardShortcut(.defaultAction).disabled(testing || !hasChanges)
            }
        }.frame(height: Space.page)
        if let result {
            Label(result.title, systemImage: result == .works ? "checkmark.circle" : "exclamationmark.triangle")
                .foregroundStyle(result == .works ? Onset.secondary : Onset.danger)
        }
        if let detail = result?.detail { Text(detail).foregroundStyle(Onset.danger).textSelection(.enabled) }
        else if let message { Text(message).muted() }
        else if !canTest && enabled { Text("Save your changes before testing.").muted() }
    }
    private func chooseModel(_ newValue: String) {
        if store.chooseLocalModel(newValue.isEmpty ? nil : ModelId(newValue)) { model = newValue }
    }
    private func test() async {
        testing = true
        message = nil
        result = nil
        defer { testing = false }
        let request = config
        do {
            let verdict = try await store.engine.testConnection(preset.id)
            if request == config && canTest { result = verdict }
        } catch {
            if request == config && canTest { message = error.userMessage }
        }
    }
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
