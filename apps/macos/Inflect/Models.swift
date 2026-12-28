import InflectCore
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
    var facts: String { [language, size].filter { !$0.isEmpty }.joined(separator: ", ") }
    /// What it is good at, then its size.
    var about: String { [description, facts].compactMap { $0 }.joined(separator: " ") }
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
    @State private var showSpeech = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PageHeader("Models") {
                if !store.engine.isDemo {
                    Button("Import…", systemImage: "folder") { importing = true }
                }
                Button("Add from Hugging Face", systemImage: "plus") { adding = true }
                    .buttonStyle(store.activeModel == nil ? .other : .main)
            }
            ScrollViewReader { reader in
                ScrollView {
                    VStack(alignment: .leading, spacing: Space.section) {
                        speech.id(ModelKind.speech)
                        ConnectedServices().id(ModelKind.llm)
                        rewriting
                        if store.diskBytes > 0 {
                            HStack {
                                Text("\(ModelSpec.format(store.diskBytes)) on this Mac").muted()
                                Spacer()
                                Button("Manage storage") { storage = true }
                            }
                        }
                    }.padding(.top, Space.inset).padding(.bottom, Space.section)
                }.scrollerInMargin()
                    .task(id: store.modelKind) {
                        guard let kind = store.modelKind else { return }
                        if kind == .speech { showSpeech = true }
                        // The groups have no place yet when the page has only just appeared.
                        try? await Task.sleep(for: .milliseconds(50))
                        reader.scrollTo(kind, anchor: .top)
                        store.modelKind = nil
                    }
            }
        }
        .motion(store.catalog.map(\.id))
        .motion(store.installed.map(\.spec.id))
        .motion(store.activeModel?.id)
        .motion(store.languageModel?.id)
        .fileImporter(isPresented: $importing, allowedContentTypes: [UTType(filenameExtension: "gguf") ?? .data]) { result in
            Task {
                do {
                    let file = try result.get()
                    let kind = try await store.engine.importModel(file.path)
                    store.reload()
                    store.modelKind = kind
                } catch { store.error = error.userMessage }
            }
        }
        .sheet(isPresented: $adding) { AddModel() }
        .sheet(isPresented: $storage) { StorageManager() }
    }

    private var speech: some View {
        let installed = store.installed.contains { $0.spec.kind == .speech }
        return CardGroup(CoreCopy.modelsSpeech, about: modelsSpeechAbout(installed: installed, inUse: store.activeModel != nil)) {
            let active = store.activeModel
            let others = store.catalog.filter { $0.kind == .speech && $0.id != active?.id }
            if let active {
                ModelRow(model: active, expanded: others.isEmpty ? nil : $showSpeech)
            }
            let choices = others.filter { active == nil || showSpeech || store.progress[$0.id] != nil }
            ForEach(choices) { model in
                if active != nil || model.id != choices.first?.id { Rule() }
                ModelRow(model: model)
                    .buttonStyle(active == nil && model.recommended ? .main : .other)
            }
        }
    }

    private var rewriting: some View {
        let models = store.catalog.filter { $0.kind == .llm }
        let about = store.languageModels.about
        let timed = models.contains { $0.rewritingGuide != nil }
        return CardGroup(CoreCopy.modelsRewriting, about: timed ? "\(about) \(CoreCopy.rewritingTimes)" : about) {
            ForEach(models) { model in
                if model.id != models.first?.id { Rule() }
                ModelRow(model: model)
            }
            if let active = store.languageModel {
                Rule()
                ConnectionTest(title: "Test the model", idle: "Checks that it loads and answers.") { try await $0.testConnection("local") }.id(active.id)
            }
        }
    }
}

/// A model, what it is good at, and the one thing to do with it.
private struct ModelRow: View {
    @Environment(Store.self) private var store
    let model: ModelSpec
    var expanded: Binding<Bool>?
    @State private var deleting: ModelSpec?

    var body: some View {
        VStack(alignment: .leading, spacing: Space.gap) {
            HStack(spacing: Space.row) {
                VStack(alignment: .leading, spacing: Space.unit) {
                    HStack(spacing: Space.small) {
                        Text(model.name).font(Type.label.weight(DesignTokens.TypeWeight.medium)).lineLimit(2).help(model.license)
                        if let bestFor = model.bestFor { Text(bestFor).pill().besideName() }
                    }
                    let about = model.rewritingGuide ?? model.about
                    Text(about).font(Type.body).muted().lineLimit(2).help(about)
                }.frame(maxWidth: .infinity, alignment: .leading)
                HStack(spacing: Space.small) {
                    control
                    if canGo {
                        Button("Delete \(model.name)", systemImage: "trash") { deleting = model }.buttonStyle(.icon)
                            .help(CoreCopy.modelDelete).rowEnd()
                    }
                }.fixedSize()
            }
            ModelDownloadStatus(model: model).motion(store.progress[model.id] != nil)
        }.cardRow().confirmsDeletion(of: $deleting)
    }

    /// It is on the disk, and Onset can dictate without it.
    private var canGo: Bool {
        model.id != store.activeModel?.id && store.installed.contains { $0.spec.id == model.id }
    }

    @ViewBuilder private var control: some View {
        let speech = model.kind == .speech
        if model.id == (speech ? store.activeModel : store.languageModel)?.id {
            HStack(spacing: Space.gap) {
                Label(CoreCopy.modelInUse, systemImage: "checkmark").font(Type.control)
                    .foregroundStyle(Onset.success).accessibilityLabel("\(model.name) is in use")
                if let expanded {
                    Button(expanded.wrappedValue ? CoreCopy.modelShowLess : CoreCopy.modelChange) { expanded.wrappedValue.toggle() }
                        .accessibilityLabel(expanded.wrappedValue ? CoreCopy.modelShowLess : "\(CoreCopy.modelChange) \(model.name)")
                }
            }
        } else if store.installed.contains(where: { $0.spec.id == model.id }) {
            Button(CoreCopy.modelUse) {
                if speech { store.perform { try $0.selectModel(model.id) } } else { store.useLanguageModel(model) }
            }.accessibilityLabel("Use \(model.name)")
        } else {
            ModelDownloadButton(model: model)
        }
    }
}

/// Starts, cancels or retries the download of `model`.
struct ModelDownloadButton: View {
    @Environment(Store.self) private var store
    @State private var license: FfiModelLicense?
    let model: ModelSpec
    var title = CoreCopy.modelDownload

    var body: some View {
        if let progress = store.progress[model.id] {
            switch progress.phase {
            case .failed:
                Button("Try again") { store.perform { try $0.download(model) } }.accessibilityLabel("Retry download of \(model.name)")
            case .verifying, .completed:
                Text(progress.activity).muted()
            default:
                Button("Cancel") { store.cancelDownload(model.id) }.accessibilityLabel("Cancel download of \(model.name)")
            }
        } else {
            Button(title, systemImage: "arrow.down.to.line") {
                license = modelLicense(license: model.license)
                if license == nil { store.perform { try $0.download(model) } }
            }
            .accessibilityLabel("Download \(model.name)")
            .sheet(item: $license) { LicenseSheet(model: model, license: $0) }
        }
    }
}

extension FfiModelLicense: @retroactive Identifiable {
    public var id: String { page }
}

/// What the license of `model` asks for, before its download.
struct LicenseSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let model: ModelSpec
    let license: FfiModelLicense

    var body: some View {
        SheetPage(model.name) {
            Text(license.about).foregroundStyle(Onset.secondary).fixedSize(horizontal: false, vertical: true)
        } buttons: {
            if let page = URL(string: license.page) {
                Link("\(license.read) ↗", destination: page).buttonStyle(.textLink)
            }
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button("Download") {
                dismiss()
                store.perform { try $0.download(model) }
            }.buttonStyle(.main).keyboardShortcut(.defaultAction)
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

struct AddModel: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State var kind = ModelKind.speech
    @State var link = ""
    @State var model: ModelSpec?
    @State private var error: String?
    @State private var checking = false
    @State private var files: [ModelCandidate] = []
    @State private var results: [String] = []
    @State private var choice: ModelCandidate?
    var body: some View {
        SheetPage("Add from Hugging Face") {
            Text(store.engine.isDemo ? "Paste a public model link to check its files." : "Paste a public link or search by name, then choose a GGUF file.")
                .muted().fixedSize(horizontal: false, vertical: true)
            Segments(items: ModelKind.choices, selection: $kind, label: "Model type")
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

private struct DeletionQuestion: ViewModifier {
    @Environment(Store.self) private var store
    @Binding var model: ModelSpec?

    func body(content: Content) -> some View {
        content.confirmationDialog("Delete \(model?.name ?? "model")?", isPresented: Binding(
            get: { model != nil }, set: { if !$0 { model = nil } }
        ), presenting: model) { model in
            Button(CoreCopy.modelDelete, systemImage: "trash", role: .destructive) { store.perform { try $0.deleteModel(model.id) } }
        } message: { _ in Text(CoreCopy.modelDeleteAbout) }
    }
}

private extension View {
    /// Asks before `model` is deleted from the disk.
    func confirmsDeletion(of model: Binding<ModelSpec?>) -> some View { modifier(DeletionQuestion(model: model)) }
}

struct StorageManager: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var deleting: ModelSpec?
    var body: some View {
        SheetPage("Manage storage") {
            Text("\(ModelSpec.format(store.diskBytes)) on disk, including partial downloads and linked files.").muted()
            if store.installed.isEmpty {
                Text("No downloaded models.").muted()
            } else if store.installed.count <= 6 {
                installedModels
            } else {
                ScrollView { installedModels }.scrollerInMargin(Space.menu).frame(height: LayoutSize.sheetList)
            }
        } buttons: {
            Spacer()
            Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
        }
        .motion(store.installed.map(\.spec.id))
        .confirmsDeletion(of: $deleting)
    }

    private var installedModels: some View {
        Card {
            ForEach(store.installed.map(\.spec)) { model in
                if model.id != store.installed.first?.spec.id { Rule() }
                SettingRow(model.name, help: model.details) {
                    Button("Delete…", systemImage: "trash", role: .destructive) { deleting = model }
                        .fixedSize().accessibilityLabel("Delete \(model.name)")
                }
            }
        }
    }
}
