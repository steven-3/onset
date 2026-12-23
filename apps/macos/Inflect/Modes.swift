import InflectCore
import SwiftUI

struct ModesPage: View {
    @Environment(Store.self) private var store
    @State var edit: Mode?
    @State private var preview: Mode?

    var body: some View {
        if let mode = edit {
            ModeEditor(mode: mode) { edit = nil }
        } else {
            VStack(spacing: 0) {
                PageHeader(title: "Modes") {
                    Button("New mode", systemImage: "plus") { edit = Mode(name: "", kind: .custom(instructions: "")) }.action()
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: Space.tight) {
                        Text("Example dictation").captionLabel()
                        Text("“Um, can we, like, move the meeting to two PM?”")
                            .font(Type.section.weight(.medium)).tracking(-TypeSize.section * 0.03)
                            .padding(.top, Space.unit).padding(.bottom, Space.section)
                        ForEach(store.settings.modes.filter { !$0.custom }) { row($0) }
                        let custom = store.settings.modes.filter(\.custom)
                        if !custom.isEmpty {
                            Text("Custom").captionLabel().padding(.top, Space.gap)
                            ForEach(custom) { row($0) }
                        }
                    }.padding(.vertical, Space.section)
                }.scrollerInMargin()
            }.sheet(item: $preview) { ModePreview(mode: $0) }
        }
    }
    private func row(_ mode: Mode) -> some View {
        let active = mode.id == store.settings.mode
        return HStack(spacing: Space.row) {
            VStack(alignment: .leading, spacing: Space.row) {
                HStack(alignment: .firstTextBaseline, spacing: 0) {
                    Text(mode.name).font(Type.intro.weight(.semibold))
                        .lineLimit(2).truncationMode(.tail).help(mode.name)
                        .padding(.trailing, Space.gap).frame(width: WorkspaceSize.modeName, alignment: .leading)
                    Text(mode.summary).muted().lineLimit(2).help(mode.summary)
                }
                if let example = mode.example {
                    Text(example).font(Type.entry).foregroundStyle(Onset.secondary)
                }
                if mode.polish == .llm("local") && store.missingLanguageModel != nil {
                    Button(CoreCopy.languageModelNeeded, systemImage: "arrow.up.right") { store.section = .providers }
                        .link().font(Type.small)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
            if mode.custom {
                Button("Edit \(mode.name)", systemImage: "pencil") { edit = mode }
                    .buttonStyle(QuietButton()).labelStyle(.iconOnly)
            }
            Button("Try", systemImage: "play") { preview = mode }.buttonStyle(QuietButton()).fixedSize()
                .accessibilityLabel("Try \(mode.name)")
            Group {
                if active {
                    Text("Active").fontWeight(.medium)
                } else {
                    Button { store.update { $0.mode = mode.id } } label: {
                        Text("Use").frame(width: WorkspaceSize.modeAction - Space.section)
                    }.accessibilityLabel("Use \(mode.name)")
                }
            }.frame(width: WorkspaceSize.modeAction, alignment: .trailing)
        }.padding(Space.row).frame(minHeight: WorkspaceSize.row)
            .selectionFill(active)
    }
}

extension Mode {
    var custom: Bool { if case .custom = kind { true } else { false } }
    var summary: String { modeSummary(kind: kind) }
    var example: String? { modeExample(kind: kind) }
}

private struct ModeEditor: View {
    @Environment(Store.self) private var store
    @State var mode: Mode
    let close: () -> Void
    private var existing: Bool { store.settings.modes.contains { $0.id == mode.id } }
    private var instructions: Binding<String> {
        Binding(get: { if case let .custom(text) = mode.kind { text } else { "" } },
                set: { mode.kind = .custom(instructions: $0) })
    }
    var body: some View {
        VStack(spacing: 0) {
            PageHeader(title: existing ? "Edit mode" : "New mode") {
                Button("All modes", systemImage: "chevron.left", action: close).link()
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    TextField("Name", text: $mode.name).field().labeled("Name")
                    TextEditor(text: instructions).editorNavigation().font(.system(size: TypeSize.label)).lineSpacing(Space.unit).scrollContentBackground(.hidden)
                        .padding(Space.inset).frame(height: EditorSize.instructions)
                        .background(Onset.inset, in: .rect(cornerRadius: Radius.control)).modifier(FieldOutline())
                        .labeled("Instructions").padding(.vertical, Space.section)
                    VStack(spacing: 0) {
                        HStack {
                            Picker("Rewrite with", selection: $mode.polish) {
                                HStack {
                                    Text(store.engine.isDemo ? "None" : "Rules only")
                                    Spacer()
                                    Text(store.engine.isDemo ? "Use the original transcript" : "Skip AI instructions").muted()
                                }.tag(PolishBackend.rules)
                                HStack {
                                    Text("Local model")
                                    Spacer()
                                    Text("Built-in").muted()
                                }.tag(PolishBackend.llm("local"))
                                ForEach(store.settings.providers.filter { $0.id != "local" }) { item in
                                    Text(item.name).lineLimit(2).help(item.name).tag(PolishBackend.llm(item.id))
                                }
                            }.labelsHidden().pickerStyle(.radioGroup).padding(.vertical, Space.gap)
                        }.frame(minHeight: EditorSize.minimumOptions)
                        Rule()
                        HStack {
                            Text("Provider")
                            Spacer()
                            Button("Set up a provider") { store.section = .providers }.link()
                        }.frame(height: EditorSize.action)
                    }.padding(.horizontal, Space.row).card().labeled("Rewrite with", group: true)
                    if case let .llm(id) = mode.polish, id != "local" {
                        let name = store.settings.providers.first { $0.id == id }?.name ?? id.value
                        Label("This mode sends text to \(name). Audio stays on this Mac.", systemImage: "arrow.up.right")
                            .muted().padding(.vertical, Space.row)
                    } else if mode.polish == .rules {
                        Label("Text stays on this Mac.", systemImage: "lock").muted().padding(.vertical, Space.row)
                    } else if store.languageModels.isEmpty {
                        VStack(alignment: .leading, spacing: Space.gap) {
                            Text(CoreCopy.languageModelNeeded).fontWeight(.medium)
                            LanguageModelMissing()
                        }.padding(.vertical, Space.row)
                    } else {
                        Label(CoreCopy.languageModelKeepsText, systemImage: "lock").muted().padding(.vertical, Space.row)
                    }
                    Rule()
                    HStack {
                        if existing {
                            Button("Delete mode", role: .destructive) {
                                if store.perform({ try $0.deleteMode(mode.id) }) { close() }
                            }
                        }
                        Spacer()
                        Button("Cancel", action: close).buttonStyle(ActionButton()).keyboardShortcut(.cancelAction)
                        Button(existing ? "Save changes" : "Create mode") {
                            if store.perform({ engine in
                                if existing { try engine.updateMode(mode) } else { try engine.createMode(mode) }
                            }) { close() }
                        }.keyboardShortcut(.defaultAction).action()
                            .disabled(mode.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                                      instructions.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }.frame(height: EditorSize.footer)
                }
            }.scrollerInMargin()
        }
    }
}

func providerPicker(_ store: Store, polish: Binding<PolishBackend>) -> some View {
    Picker("Rewrite with", selection: polish) {
        Text(store.engine.isDemo ? "None" : "Rules only").tag(PolishBackend.rules)
        Text("Built-in").tag(PolishBackend.llm("local"))
        ForEach(store.settings.providers.filter { $0.id != "local" }) { item in Text(item.name).tag(PolishBackend.llm(item.id)) }
    }.labelsHidden().frame(width: EditorSize.rewrite)
}

struct ModePreview: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let mode: Mode
    @State private var text = "Um, can we move the meeting to two PM?"
    @State private var result: PreviewResult?
    @State private var message: String?
    @State private var working = false

    var body: some View {
        VStack(alignment: .leading, spacing: Space.row) {
            Text("Try \(mode.name)").font(.title2.bold()).lineLimit(2).help(mode.name)
            if case let .llm(id) = mode.polish, id != "local" {
                Text("This sends the sample text to \(store.settings.providers.first { $0.id == id }?.name ?? id.value).")
                    .muted()
            }
            TextField("Sample transcript", text: $text, axis: .vertical).lineLimit(2...6).disabled(working)
                .textFieldStyle(.plain).padding(Space.inset)
                .background(Onset.inset, in: .rect(cornerRadius: Radius.control)).modifier(FieldOutline())
                .accessibilityLabel("Sample transcript")
                .onChange(of: text) { result = nil; message = nil }
            if let result {
                ScrollView {
                    Text(result.text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                }.scrollerInMargin(Space.gap).frame(maxHeight: EditorSize.preview).padding(Space.gap).card()
                if let fallback = result.fallback { Text("Used rules only. \(fallback)").muted() }
            }
            if let message { Text(message).foregroundStyle(Onset.danger) }
            HStack {
                Spacer()
                Button("Done") { dismiss() }.buttonStyle(ActionButton()).keyboardShortcut(.cancelAction)
                Button(working ? "Checking…" : "Try this mode") {
                    working = true
                    result = nil
                    message = nil
                    Task {
                        defer { working = false }
                        do { result = try await store.preview(text, mode: mode.id) }
                        catch { message = error.userMessage }
                    }
                }.action().keyboardShortcut(.defaultAction).disabled(working || text.isEmpty)
            }
        }.padding(Space.section).frame(width: EditorSize.sheet)
    }
}
