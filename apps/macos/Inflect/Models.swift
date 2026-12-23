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

    var body: some View {
        @Bindable var store = store
        VStack(alignment: .leading, spacing: 0) {
            PageHeader(title: "Models") {
                if !store.engine.isDemo {
                    Button("Import…") { importing = true }.buttonStyle(ActionButton())
                }
                Button("Add from Hugging Face", systemImage: "plus") { adding = true }.buttonStyle(ActionButton())
            }
            HStack {
                ModelPicker(kind: $store.modelKind)
                Spacer()
                Image(systemName: "internaldrive").muted().accessibilityHidden(true)
                Text("\(ModelSpec.format(store.diskBytes)) installed").font(Type.small).muted()
            }.padding(.vertical, Space.section)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    if store.modelKind == .speech { speech } else { language }
                    HStack {
                        if store.modelKind == .llm {
                            Button("Configure other providers", systemImage: "arrow.up.right") { store.section = .providers }.link()
                        }
                        Spacer()
                        Button("Manage storage", systemImage: "internaldrive") { storage = true }.buttonStyle(QuietButton())
                    }.padding(.vertical, Space.row)
                }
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
    }

    @ViewBuilder private var speech: some View {
        if let model = store.activeModel {
            HStack(spacing: Space.gap) {
                VStack(alignment: .leading, spacing: Space.small) {
                    Text("Active on this Mac").captionLabel()
                    Text(model.name).font(Type.section).tracking(-TypeSize.section * 0.03)
                        .lineLimit(2).truncationMode(.tail).help(model.name)
                    Text([model.language, model.license].filter { !$0.isEmpty }.joined(separator: " · "))
                        .foregroundStyle(Onset.secondary).oneLine(model.details)
                }.frame(maxWidth: .infinity, alignment: .leading)
            }.padding(Space.row).selectionFill(true)
        } else {
            Text("Choose a speech model").font(Type.section).padding(.vertical, Space.gap)
        }
        let available = store.catalog.filter { $0.kind == .speech && $0.id != store.activeModel?.id }
        if !available.isEmpty {
            HStack(spacing: 0) {
                Text("Available models").frame(maxWidth: .infinity, alignment: .leading)
                Text("Download size").frame(width: WorkspaceSize.modelSize, alignment: .trailing)
                Spacer().frame(width: WorkspaceSize.modelAction)
            }.captionLabel().padding(.top, Space.section).padding(.bottom, Space.gap)
            Rule()
        }
        ForEach(available) { model in
            HStack(spacing: 0) {
                VStack(alignment: .leading, spacing: Space.tight) {
                    Text(model.name).font(Type.entry.weight(.semibold)).lineLimit(2).truncationMode(.tail).help(model.name)
                    let capability = model.capabilities.vocabularyHints ? "Custom vocabulary" : model.license
                    let detail = [model.language, capability].filter { !$0.isEmpty }.joined(separator: " · ")
                    Text(detail).muted().lineLimit(1).help(model.description ?? detail)
                }.padding(.trailing, Space.gap).frame(maxWidth: .infinity, alignment: .leading)
                Text(model.size).frame(width: WorkspaceSize.modelSize, alignment: .trailing).muted()
                ModelDownloadButton(model: model).frame(width: WorkspaceSize.modelAction, alignment: .trailing)
            }.padding(.vertical, Space.inset).frame(minHeight: WorkspaceSize.modelHeight)
            ModelDownloadStatus(model: model).motion(store.progress[model.id] != nil)
            Rule()
        }
    }

    @ViewBuilder private var language: some View {
        HStack(spacing: EditorSize.inset) {
            Image(systemName: "sparkles").accessibilityHidden(true).font(.title).foregroundStyle(Onset.secondary)
                .frame(width: Space.block, height: Space.block)
            VStack(alignment: .leading, spacing: Space.unit) {
                Text("Built-in language model").font(.system(size: TypeSize.entry, weight: .semibold))
                Text("Free · Rewrites text locally · No API key").muted()
            }
            Spacer()
        }.padding(.horizontal, Space.menu).frame(height: EditorSize.modelInfo).card()
        ForEach(store.catalog.filter { $0.kind == .llm }) { model in
            HStack {
                VStack(alignment: .leading, spacing: Space.unit) {
                    Text(model.name).fontWeight(.medium).lineLimit(2).truncationMode(.tail).help(model.name)
                    Text(model.description ?? model.details).lineLimit(1).muted().help(model.description ?? model.details)
                }
                Spacer()
                Text(model.size).font(Type.small).muted().fixedSize()
                ModelDownloadButton(model: model).fixedSize()
            }.padding(.vertical, Space.inset).frame(minHeight: EditorSize.modelRow)
            ModelDownloadStatus(model: model).motion(store.progress[model.id] != nil)
            Rule()
        }
        HStack {
            Text("Rewriting by mode").sectionTitle(EditorSize.option)
            Button("Edit modes", systemImage: "pencil") { store.section = .modes }.link()
        }.padding(.top, Space.row)
        Rule()
        ForEach(store.settings.modes) { mode in
            HStack {
                Text(mode.name).font(.system(size: TypeSize.label, weight: .medium)).lineLimit(2).help(mode.name)
                Spacer()
                if mode.kind == .raw { Text("No rewriting").muted() }
                else {
                    providerPicker(store, polish: Binding(get: { mode.polish }, set: { value in
                        var edited = mode
                        edited.polish = value
                        store.perform { try $0.updateMode(edited) }
                    })).accessibilityLabel("Rewrite \(mode.name) with")
                }
            }.padding(.vertical, Space.small).frame(minHeight: Space.block)
            Rule()
        }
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
    var bottom = Space.row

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
                    }.font(Type.small).foregroundStyle(Onset.secondary)
                }
            }.padding(.bottom, bottom)
        }
    }
}

struct ModelPicker: View {
    @Binding var kind: ModelKind
    var body: some View {
        Segments(items: ModelKind.allCases, selection: $kind, label: "Model type").frame(width: WorkspaceSize.library)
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
        VStack(alignment: .leading, spacing: EditorSize.gap) {
            Text("Add from Hugging Face").font(.system(size: TypeSize.section, weight: .bold))
            Text(store.engine.isDemo ? "Paste the link to a public model. Onset will check the files before you download anything." : "Paste a public Hugging Face link or search for a model by name. Choose a GGUF file to check before downloading.")
                .lineSpacing(Space.bar).muted().fixedSize(horizontal: false, vertical: true)
            ModelPicker(kind: $kind)
            TextField("https://huggingface.co/…", text: $link).field().labeled("Model link")
            if !results.isEmpty {
                Menu("Choose a public repository") {
                    ForEach(results, id: \.self) { repo in
                        Button(repo) { link = "https://huggingface.co/" + repo }
                    }
                }
            }
            if files.count > 1 {
                Picker("Model file", selection: $choice) {
                    Text("Choose a GGUF file").tag(ModelCandidate?.none)
                    ForEach(files, id: \.filename) { file in
                        Text("\(file.filename) · \(ModelSpec.format(file.sizeBytes))").tag(Optional(file))
                    }
                }.disabled(checking)
            }
            if let model {
                HStack(spacing: Space.gap) {
                    Image(systemName: "cube").accessibilityHidden(true).font(.title2).foregroundStyle(Onset.secondary)
                    VStack(alignment: .leading, spacing: Space.bar) {
                        Text(model.name).font(.system(size: TypeSize.label, weight: .semibold))
                        Text(model.details).muted()
                        if !store.engine.isDemo { Text("\(model.kind.rawValue) model").pill() }
                    }
                    Spacer()
                }.padding(Space.gap).card(Radius.row)
            }
            if let error { Text(error).foregroundStyle(Onset.danger) }
            HStack {
                if let url = URL(string: link), url.scheme == "https", url.host == "huggingface.co" {
                    Link("View model page ↗", destination: url)
                }
                Spacer()
                Button("Cancel") { dismiss() }.buttonStyle(ActionButton()).keyboardShortcut(.cancelAction)
                Button(checking ? "Checking…" : model != nil ? "Download" : choice != nil ? "Check file" :
                        link.contains("/") ? "Check model" : "Search") {
                    if let model {
                        if store.perform({ try $0.download(model) }) {
                            store.modelKind = model.kind
                            dismiss()
                        }
                    } else { Task { await resolve() } }
                }.action().keyboardShortcut(.defaultAction).disabled(link.isEmpty || checking || (files.count > 1 && choice == nil) || store.installed.contains { $0.spec.id == model?.id })
            }.frame(height: LayoutSize.primary)
        }
        .onChange(of: link) { model = nil; error = nil; files = []; choice = nil; results = [] }
        .onChange(of: choice) { model = nil; error = nil }
        .onChange(of: kind) { model = nil; error = nil }
        .padding(Space.section).frame(width: EditorSize.addModel).background(Onset.canvas)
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
        VStack(alignment: .leading, spacing: Space.row) {
            Text("Manage storage").font(.title2.bold())
            Text("\(ModelSpec.format(store.diskBytes)) on disk, including partial downloads and linked files.").muted()
            if store.installed.isEmpty {
                Text("No downloaded models.").muted()
            } else if store.installed.count <= 8 {
                installedModels
            } else {
                ScrollView { installedModels }.scrollerInMargin().frame(height: EditorSize.storageList)
            }
            HStack { Spacer(); Button("Done") { dismiss() }.keyboardShortcut(.defaultAction) }
        }.padding(Space.section).frame(width: EditorSize.storage)
        .motion(store.installed.map(\.spec.id))
        .confirmationDialog("Delete \(deleting?.name ?? "model")?", isPresented: Binding(
            get: { deleting != nil }, set: { if !$0 { deleting = nil } }
        ), presenting: deleting) { model in
            Button("Delete model", role: .destructive) { store.perform { try $0.deleteModel(model.id) } }
        }
    }

    private var installedModels: some View {
        VStack(spacing: EditorSize.inset) {
            ForEach(store.installed.map(\.spec)) { model in
                HStack {
                    Text(model.name).lineLimit(2).truncationMode(.tail).help(model.name)
                    Spacer()
                    Text(model.size).font(Type.small).muted().fixedSize()
                    Button("Delete…", role: .destructive) { deleting = model }
                        .fixedSize().accessibilityLabel("Delete \(model.name)")
                }
            }
        }
    }
}
