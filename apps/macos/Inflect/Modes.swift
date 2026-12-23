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
                PageHeader("Modes") {
                    Button("New mode", systemImage: "plus") { edit = Mode(name: "", kind: .custom(instructions: "")) }
                        .buttonStyle(.main)
                }
                ScrollView {
                    Card {
                        ForEach(store.settings.modes) { mode in
                            if mode.id != store.settings.modes.first?.id { Rule() }
                            row(mode)
                        }
                    }.padding(.top, Space.inset).padding(.bottom, Space.section)
                }.scrollerInMargin()
            }.sheet(item: $preview) { ModePreview(mode: $0) }
        }
    }

    private func row(_ mode: Mode) -> some View {
        let active = mode.id == store.settings.mode
        return HStack(spacing: Space.small) {
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(mode.name).font(Type.label).lineLimit(2).help(mode.name)
                Text(mode.summary).font(Type.body).muted().lineLimit(2).help(mode.summary)
                if mode.polish == .llm("local") && store.missingLanguageModel != nil {
                    Button(CoreCopy.languageModelNeeded) { store.openLanguageModels() }.buttonStyle(.textLink)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
            if mode.custom {
                Button("Edit \(mode.name)", systemImage: "pencil") { edit = mode }.buttonStyle(.icon)
            }
            Button("Try") { preview = mode }.buttonStyle(.quiet).accessibilityLabel("Try \(mode.name)")
            if active {
                Image(systemName: "checkmark").font(Type.control).frame(width: LayoutSize.control)
                    .accessibilityLabel("\(mode.name) is in use")
            } else {
                Button("Use") { store.update { $0.mode = mode.id } }.accessibilityLabel("Use \(mode.name)")
            }
        }.cardRow()
    }
}

extension Mode {
    var custom: Bool { if case .custom = kind { true } else { false } }
    var summary: String { modeSummary(kind: kind) }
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
            PageHeader(existing ? "Edit mode" : "New mode") {
                Button("All modes", systemImage: "chevron.left", action: close).buttonStyle(.quiet)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: Space.section) {
                    LineField("Name", text: $mode.name).labeled("Name")
                    TextEditor(text: instructions).editorNavigation().fieldArea().frame(height: EditorSize.instructions)
                        .labeled("Instructions")
                    CardGroup("Rewrite with") {
                        SettingRow("Rewrite with", help: rewriteNote) { providerPicker(store, polish: $mode.polish, label: "Rewrite with") }
                        if mode.polish == .llm("local") && store.languageModels.isEmpty {
                            Rule()
                            VStack(alignment: .leading, spacing: Space.gap) {
                                Text(CoreCopy.languageModelNeeded).font(Type.label)
                                LanguageModelMissing()
                            }.cardRow()
                        }
                        Rule()
                        SettingRow("Connected services") {
                            Button("Set up a service") { store.openLanguageModels() }
                        }
                    }
                    HStack(spacing: Space.small) {
                        if existing {
                            Button("Delete mode", role: .destructive) {
                                if store.perform({ try $0.deleteMode(mode.id) }) { close() }
                            }.buttonStyle(.quiet)
                        }
                        Spacer()
                        Button("Cancel", action: close).keyboardShortcut(.cancelAction)
                        Button(existing ? "Save changes" : "Create mode") {
                            if store.perform({ engine in
                                if existing { try engine.updateMode(mode) } else { try engine.createMode(mode) }
                            }) { close() }
                        }.keyboardShortcut(.defaultAction).buttonStyle(.main)
                            .disabled(mode.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                                      instructions.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }.padding(.top, Space.inset).padding(.bottom, Space.section)
            }.scrollerInMargin()
        }
    }

    /// Where the text goes with the chosen way to rewrite.
    private var rewriteNote: String? {
        switch mode.polish {
        case .rules: return "Text stays on this Mac."
        case .llm("local"): return store.languageModels.isEmpty ? nil : CoreCopy.languageModelKeepsText
        case let .llm(id):
            let name = store.settings.providers.first { $0.id == id }?.name ?? id.value
            return "This mode sends text to \(name). Audio stays on this Mac."
        }
    }
}

/// What rewrites the words of a mode.
func providerPicker(_ store: Store, polish: Binding<PolishBackend>, label: String) -> some View {
    let rules = store.engine.isDemo ? "None" : "Rules only"
    let others = store.settings.providers.filter { $0.id != "local" }
    let value = switch polish.wrappedValue {
    case .rules: rules
    case .llm("local"): "Built-in"
    case let .llm(id): others.first { $0.id == id }?.name ?? id.value
    }
    return MenuButton(label, value: value) {
        Picker(label, selection: polish) {
            Text(rules).tag(PolishBackend.rules)
            Text("Built-in").tag(PolishBackend.llm("local"))
            ForEach(others) { item in Text(item.name).tag(PolishBackend.llm(item.id)) }
        }.pickerStyle(.inline)
    }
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
        SheetPage("Try \(mode.name)", width: EditorSize.sheet) {
            if case let .llm(id) = mode.polish, id != "local" {
                Text("This sends the sample text to \(store.settings.providers.first { $0.id == id }?.name ?? id.value).")
                    .muted()
            }
            TextField("Sample transcript", text: $text, axis: .vertical).lineLimit(2...6).disabled(working)
                .fieldArea().accessibilityLabel("Sample transcript")
                .onChange(of: text) { result = nil; message = nil }
            if let result {
                ScrollView {
                    Text(result.text).words().textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                }.scrollerInMargin(Space.gap).frame(maxHeight: EditorSize.preview).padding(Space.gap).card()
                if let fallback = result.fallback { Text("Used rules only. \(fallback)").muted() }
            }
            if let message { Text(message).foregroundStyle(Onset.danger) }
        } buttons: {
            Spacer()
            Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            Button(working ? "Checking…" : "Try this mode") {
                working = true
                result = nil
                message = nil
                Task {
                    defer { working = false }
                    do { result = try await store.preview(text, mode: mode.id) }
                    catch { message = error.userMessage }
                }
            }.buttonStyle(.main).keyboardShortcut(.defaultAction).disabled(working || text.isEmpty)
        }
    }
}
