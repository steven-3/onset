import SwiftUI
import UniformTypeIdentifiers

extension ModelSpec {
    var size: String { Self.format(sizeBytes) }
    static func format(_ bytes: UInt64) -> String {
        if bytes >= 1_000_000_000 { return String(format: "%.2f GB", Double(bytes) / 1e9) }
        return "\(bytes / 1_000_000) MB"
    }
    var language: String {
        if languages.isEmpty { return "" }
        if languages == ["en"] { return "English" }
        return "\(languages.count) languages"
    }
    var details: String { [size, language, license].filter { !$0.isEmpty }.joined(separator: " · ") }
}

extension DownloadProgress {
    var fraction: Double {
        guard let totalBytes, totalBytes > 0 else { return 0 }
        return min(Double(downloadedBytes) / Double(totalBytes), 1)
    }
    var percent: String { (totalBytes ?? 0) > 0 ? "\(Int((fraction * 100).rounded()))%" : "…" }
    var activity: String {
        switch phase {
        case .resolving: "Preparing…"
        case .verifying: "Verifying…"
        case .completed: "Finishing…"
        default: "Downloading…"
        }
    }
}

struct ModelsPage: View {
    @Environment(Store.self) private var store
    @State private var adding = false
    @State private var storage = false
    @State private var importing = false
    @State private var service: ProviderPreset?

    var body: some View {
        @Bindable var store = store
        VStack(alignment: .leading, spacing: 0) {
            PageHeader("Models") {
                if !store.engine.isDemo {
                    Button("Import…") { importing = true }
                }
                Button("Add from Hugging Face", systemImage: "plus") { adding = true }
            }
            ScrollView {
                VStack(alignment: .leading, spacing: Space.section) {
                    HStack {
                        ModelPicker(kind: $store.modelKind)
                        Spacer()
                        Text("\(ModelSpec.format(store.diskBytes)) installed").muted()
                        Button("Manage storage") { storage = true }.buttonStyle(.quiet)
                    }
                    if store.modelKind == .speech { speech } else { language }
                }.padding(.top, Space.inset).padding(.bottom, Space.section)
            }.scrollerInMargin()
        }
        .motion(store.catalog.map(\.id))
        .motion(store.installed.map(\.spec.id))
        .motion(store.activeModel?.id)
        .motion(store.modelKind)
        .fileImporter(isPresented: $importing, allowedContentTypes: [UTType(filenameExtension: "gguf") ?? .data]) { result in
            Task {
                do {
                    let file = try result.get()
                    store.modelKind = try await store.engine.importModel(file.path)
                    store.reload()
                } catch { store.error = error.userMessage }
            }
        }
        .sheet(isPresented: $adding) { AddModel(kind: store.modelKind) }
        .sheet(isPresented: $storage) { StorageManager() }
        .sheet(item: $service) { ServiceSheet(preset: $0, saved: saved($0)) }
    }

    private var speech: some View {
        CardGroup("Speech") {
            let models = store.catalog.filter { $0.kind == .speech }
            ForEach(models) { model in
                if model.id != models.first?.id { Rule() }
                let good = model.capabilities.vocabularyHints ? "Custom vocabulary" : model.license
                ModelRow(model: model, detail: [model.language, good, model.size].filter { !$0.isEmpty }.joined(separator: " · "))
            }
        }
    }

    @ViewBuilder private var language: some View {
        CardGroup("Rewriting on this device") {
            LanguageModelSettings()
            ForEach(store.catalog.filter { $0.kind == .llm }) { model in
                Rule()
                ModelRow(model: model, detail: [model.description ?? model.license, model.size].joined(separator: " · "))
            }
        }
        CardGroup("Rewriting by mode") {
            let modes = store.settings.modes.filter { $0.kind != .raw }
            ForEach(modes) { mode in
                if mode.id != modes.first?.id { Rule() }
                SettingRow(mode.name) {
                    providerPicker(store, polish: Binding(get: { mode.polish }, set: { value in
                        var edited = mode
                        edited.polish = value
                        store.perform { try $0.updateMode(edited) }
                    }), label: "Rewrite \(mode.name) with")
                }
            }
        }
        CardGroup("Connected services") {
            let services = ProviderPreset.services.filter { !store.engine.isDemo || !["cerebras", "together"].contains($0.id.value) }
            ForEach(services) { item in
                if item != services.first { Rule() }
                let on = saved(item) != nil
                SettingRow(item.rawValue) {
                    if on { Label("Connected", systemImage: "checkmark").foregroundStyle(Onset.secondary) }
                    Button(on ? "Edit" : "Set up") { service = item }
                        .accessibilityLabel("\(on ? "Edit" : "Set up") \(item.rawValue)")
                }
            }
        }
    }

    private func saved(_ preset: ProviderPreset) -> ProviderConfig? {
        store.settings.providers.first { $0.id == preset.id }
    }
}

/// A model, what it is good at, and the one thing to do with it.
private struct ModelRow: View {
    @Environment(Store.self) private var store
    let model: ModelSpec
    let detail: String

    var body: some View {
        VStack(alignment: .leading, spacing: Space.gap) {
            HStack(spacing: Space.row) {
                VStack(alignment: .leading, spacing: Space.unit) {
                    Text(model.name).font(Type.label).lineLimit(2).help(model.name)
                    Text(detail).font(Type.body).muted().lineLimit(2).help(model.description ?? detail)
                }.frame(maxWidth: .infinity, alignment: .leading)
                if model.id == store.activeModel?.id {
                    Image(systemName: "checkmark").font(Type.control).frame(width: LayoutSize.control)
                        .accessibilityLabel("\(model.name) is in use")
                } else {
                    ModelDownloadButton(model: model).fixedSize()
                }
            }
            ModelDownloadStatus(model: model).motion(store.progress[model.id] != nil)
        }.cardRow()
    }
}

/// Starts, cancels or retries the download of `model`, or says that it is installed.
struct ModelDownloadButton: View {
    @Environment(Store.self) private var store
    let model: ModelSpec
    var title = "Download"

    var body: some View {
        if store.installed.contains(where: { $0.spec.id == model.id }) {
            if model.kind == .speech {
                Button("Use") { store.perform { try $0.selectModel(model.id) } }.accessibilityLabel("Use \(model.name)")
            } else { Text("Installed").pill() }
        } else if let progress = store.progress[model.id] {
            switch progress.phase {
            case .failed:
                Button("Try again") { store.perform { try $0.download(model) } }.accessibilityLabel("Retry download of \(model.name)")
            case .verifying, .completed:
                Text(progress.activity).muted()
            default:
                Button("Cancel") { store.cancelDownload(model.id) }.accessibilityLabel("Cancel download of \(model.name)")
            }
        } else {
            Button(title, systemImage: "arrow.down.to.line") { store.perform { try $0.download(model) } }
                .accessibilityLabel("Download \(model.name)")
        }
    }
}

/// How far the download of `model` is, or why it stopped. Nothing when none runs.
struct ModelDownloadStatus: View {
    @Environment(Store.self) private var store
    let model: ModelSpec

    var body: some View {
        if let value = store.progress[model.id] {
            Group {
                if case let .failed(message) = value.phase {
                    Label(message, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(Onset.danger).textSelection(.enabled)
                } else {
                    HStack(spacing: Space.menu) {
                        ProgressView(value: value.fraction).progressViewStyle(OnsetProgress()).accessibilityLabel(model.name)
                        if value.phase == .downloading {
                            let total = value.totalBytes.map { " / " + ModelSpec.format($0) } ?? ""
                            Text("\(ModelSpec.format(value.downloadedBytes))\(total)  \(value.percent)")
                        } else { Text(value.activity) }
                    }.monospacedDigit().muted()
                }
            }.font(Type.body)
        }
    }
}

struct ModelPicker: View {
    @Binding var kind: ModelKind
    var body: some View {
        Segments(items: ModelKind.allCases, selection: $kind, label: "Model type")
    }
}

struct AddModel: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State var kind: ModelKind
    @State var link = ""
    @State var model: ModelSpec?
    @State private var error: String?
    @State private var checking = false
    @State private var files: [ModelCandidate] = []
    @State private var results: [String] = []
    @State private var choice: ModelCandidate?
    var body: some View {
        SheetPage("Add from Hugging Face", width: EditorSize.addModel) {
            Text(store.engine.isDemo ? "Paste the link to a public model. Onset will check the files before you download anything." : "Paste a public Hugging Face link or search for a model by name. Choose a GGUF file to check before downloading.")
                .muted().fixedSize(horizontal: false, vertical: true)
            ModelPicker(kind: $kind)
            LineField("Model link", text: $link, example: "https://huggingface.co/…").labeled("Model link")
            if !results.isEmpty {
                MenuButton("Choose a public repository", value: "Choose a public repository") {
                    ForEach(results, id: \.self) { repo in
                        Button(repo) { link = "https://huggingface.co/" + repo }
                    }
                }
            }
            if files.count > 1 {
                MenuButton("Model file", value: choice?.filename ?? "Choose a GGUF file") {
                    Picker("Model file", selection: $choice) {
                        Text("Choose a GGUF file").tag(ModelCandidate?.none)
                        ForEach(files, id: \.filename) { file in
                            Text("\(file.filename) · \(ModelSpec.format(file.sizeBytes))").tag(Optional(file))
                        }
                    }.pickerStyle(.inline)
                }.disabled(checking)
            }
            if let model {
                Card {
                    SettingRow(model.name, help: model.details) {
                        if !store.engine.isDemo { Text("\(model.kind.rawValue) model").pill() }
                    }
                }
            }
            if let error { Text(error).foregroundStyle(Onset.danger) }
        } buttons: {
            if let url = URL(string: link), url.scheme == "https", url.host == "huggingface.co" {
                Link("View model page ↗", destination: url).buttonStyle(.textLink)
            }
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button(checking ? "Checking…" : model != nil ? "Download" : choice != nil ? "Check file" :
                    link.contains("/") ? "Check model" : "Search") {
                if let model {
                    if store.perform({ try $0.download(model) }) {
                        store.modelKind = model.kind
                        dismiss()
                    }
                } else { Task { await resolve() } }
            }.buttonStyle(.main).keyboardShortcut(.defaultAction).disabled(link.isEmpty || checking || (files.count > 1 && choice == nil) || store.installed.contains { $0.spec.id == model?.id })
        }
        .onChange(of: link) { model = nil; error = nil; files = []; choice = nil; results = [] }
        .onChange(of: choice) { model = nil; error = nil }
        .onChange(of: kind) { model = nil; error = nil }
    }

    private func resolve() async {
        checking = true
        error = nil
        defer { checking = false }
        let query = link
        let requested = kind
        do {
            if !query.contains("/") {
                let found = try await store.engine.searchModels(query)
                guard query == link else { return }
                results = found
                if found.isEmpty { error = "No public models found." }
                return
            }
            let file: ModelCandidate
            if let choice { file = choice }
            else {
                let matches = try await store.engine.lookup(query)
                guard query == link, requested == kind else { return }
                files = matches
                guard let first = matches.first else {
                    error = "This repository has no GGUF files."
                    return
                }
                guard matches.count == 1 else { return }
                file = first
            }
            let result = try await store.engine.inspect(file, kind: requested)
            guard query == link, requested == kind else { return }
            model = result
            if store.installed.contains(where: { $0.spec.id == result.id }) {
                error = "This model is already installed."
            }
        } catch { if link == query { self.error = error.userMessage } }
    }
}

struct StorageManager: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var deleting: ModelSpec?
    var body: some View {
        SheetPage("Manage storage", width: EditorSize.storage) {
            Text("\(ModelSpec.format(store.diskBytes)) on disk, including partial downloads and linked files.").muted()
            if store.installed.isEmpty {
                Text("No downloaded models.").muted()
            } else if store.installed.count <= 6 {
                installedModels
            } else {
                ScrollView { installedModels }.scrollerInMargin(Space.menu).frame(height: EditorSize.storageList)
            }
        } buttons: {
            Spacer()
            Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
        }
        .motion(store.installed.map(\.spec.id))
        .confirmationDialog("Delete \(deleting?.name ?? "model")?", isPresented: Binding(
            get: { deleting != nil }, set: { if !$0 { deleting = nil } }
        ), presenting: deleting) { model in
            Button("Delete model", role: .destructive) { store.perform { try $0.deleteModel(model.id) } }
        }
    }

    private var installedModels: some View {
        Card {
            ForEach(store.installed.map(\.spec)) { model in
                if model.id != store.installed.first?.spec.id { Rule() }
                SettingRow(model.name, help: model.size) {
                    Button("Delete…", role: .destructive) { deleting = model }
                        .fixedSize().accessibilityLabel("Delete \(model.name)")
                }
            }
        }
    }
}
