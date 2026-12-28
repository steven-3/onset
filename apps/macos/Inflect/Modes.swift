import InflectCore
import SwiftUI

struct ModesPage: View {
    @Environment(Store.self) private var store
    /// Starts with the apps of Auto unfolded, also while another mode is picked.
    var showsApps = false
    @State private var edit: Mode?
    @State private var preview: Mode?
    @State private var hover: ModePick?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PageHeader("Modes") {
                Button("New mode", systemImage: "plus") { edit = Mode(name: "", kind: .custom(instructions: ""), polish: .llm("local")) }
                    .buttonStyle(.main)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: Space.section) {
                    let picked = store.settings.picked
                    Card {
                        row(nil, picked)
                        ForEach(store.settings.modes) { mode in
                            Rule()
                            row(mode, picked)
                        }
                    }
                    AutoApps(shown: showsApps)
                }.padding(.top, Space.inset).padding(.bottom, Space.section)
            }.scrollerInMargin()
        }
        .motion(store.settings.modes.map(\.id))
        .motion(store.settings.picked)
        .motion(store.settings.appStyles.rules.map(\.id))
        .sheet(item: $edit) { ModeEditor(mode: $0) }
        .sheet(item: $preview) { ModePreview(mode: $0) }
    }

    /// A mode, or Auto, which has nothing to try or edit of its own.
    private func row(_ mode: Mode?, _ picked: ModePick) -> some View {
        let pick = mode?.pick ?? .auto
        let name = mode?.name ?? CoreCopy.modeAuto
        let about = mode?.summary ?? CoreCopy.modeAutoAbout
        let active = pick == picked
        let over = hover == pick
        let use = { store.pick(pick) }
        return HStack(spacing: Space.small) {
            VStack(alignment: .leading, spacing: Space.unit) {
                Button(action: use) {
                    VStack(alignment: .leading, spacing: Space.unit) {
                        Text(name).lineLimit(2).help(name)
                            .font(Type.label.weight(active ? DesignTokens.TypeWeight.medium : DesignTokens.TypeWeight.regular))
                        Text(about).font(Type.body).muted().lineLimit(2).help(about)
                    }.multilineTextAlignment(.leading).frame(maxWidth: .infinity, alignment: .leading)
                }.buttonStyle(.bare)
                    .accessibilityLabel(name).accessibilityValue(about)
                    .accessibilityIdentifier(mode == nil ? "app_styles.enabled" : "")
                    .accessibilityHint(active ? "" : "Use this mode").accessibilityAddTraits(active ? .isSelected : [])
                if let mode, needsLocalModel(mode: mode.record), let needed = store.languageModels.needed {
                    Button(needed) { store.openLanguageModels() }.buttonStyle(.textLink)
                }
            }
            if let mode {
                HStack(spacing: 0) {
                    Button("Try \(name)", systemImage: "play") { preview = mode }.help("Try \(name)")
                    if mode.kind != .raw {
                        Button("Edit \(name)", systemImage: "pencil") { edit = mode }.help("Edit \(name)")
                    }
                }.buttonStyle(.icon).revealed(over)
            }
            Image(systemName: "checkmark").font(Type.control).foregroundStyle(Onset.link)
                .opacity(active ? 1 : 0).accessibilityHidden(true)
        }.cardRow().background(over ? Onset.button : .clear).contentShape(Rectangle())
            .onTapGesture(perform: use)
            .onHover { inside in
                if inside { hover = pick } else if hover == pick { hover = nil }
            }
            .motion(over, curve: Motion.pointer)
            .contextMenu {
                if let mode {
                    Button("Try…") { preview = mode }
                    if mode.kind != .raw { Button("Edit…") { edit = mode } }
                }
            }
    }
}

extension Mode {
    var custom: Bool { if case .custom = kind { true } else { false } }
    var summary: String { modeSummary(kind: kind) }
}

/// A mode of the user's own, or what rewrites in a built-in one.
struct ModeEditor: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State var mode: Mode
    private var existing: Bool { store.settings.modes.contains { $0.id == mode.id } }
    private var instructions: Binding<String> {
        Binding(get: { if case let .custom(text) = mode.kind { text } else { "" } },
                set: { mode.kind = .custom(instructions: $0) })
    }
    private var complete: Bool {
        !mode.custom || ![mode.name, instructions.wrappedValue].contains { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    }

    var body: some View {
        SheetPage(!mode.custom ? mode.name : existing ? "Edit mode" : "New mode") {
            if mode.custom {
                LineField("Name", text: $mode.name).labeled("Name")
                TextEditor(text: instructions).editorNavigation().fieldArea().frame(height: LayoutSize.textArea)
                    .labeled("Instructions")
            } else {
                Text(mode.summary).muted().fixedSize(horizontal: false, vertical: true)
            }
            Card {
                SettingRow("Rewrite with", help: note) { backend }
                if let missing {
                    Rule()
                    VStack(alignment: .leading, spacing: Space.gap) {
                        Text(missing).font(Type.label)
                        LanguageModelMissing()
                    }.cardRow()
                }
            }
        } buttons: {
            if existing && mode.custom {
                Button("Delete mode", systemImage: "trash", role: .destructive) {
                    if store.perform({ try $0.deleteMode(mode.id) }) { dismiss() }
                }.buttonStyle(.quiet).padding(.leading, -Space.gap)
            }
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button(existing ? "Save" : "Create mode") {
                if store.perform({ engine in
                    if existing { try engine.updateMode(mode) } else { try engine.createMode(mode) }
                }) { dismiss() }
            }.keyboardShortcut(.defaultAction).buttonStyle(.main).disabled(!complete)
        }
    }

    /// What rewrites the words of the mode.
    private var backend: some View {
        let services = store.settings.providers.filter { $0.id != "local" }
        let value = switch mode.polish {
        case .rules: "Word rules"
        case .llm("local"): "Built-in model"
        case let .llm(id): services.first { $0.id == id }?.name ?? id.value
        }
        return MenuButton("Rewrite with", value: value) {
            Picker("Rewrite with", selection: $mode.polish) {
                Text("Word rules").tag(PolishBackend.rules)
                Text("Built-in model").tag(PolishBackend.llm("local"))
                ForEach(services) { item in Text(item.name).tag(PolishBackend.llm(item.id)) }
            }.pickerStyle(.inline)
            Divider()
            Button("Connect a service…") {
                dismiss()
                store.openLanguageModels()
            }
        }
    }

    /// What the mode says when no installed model can write it.
    private var missing: String? { needsLocalModel(mode: mode.record) ? store.languageModels.needed : nil }

    /// Where the text goes with the chosen way to rewrite.
    private var note: String? {
        switch mode.polish {
        case .rules: return mode.custom ? "Word rules can’t follow instructions." : CoreCopy.languageModelKeepsText
        case .llm("local"):
            return missing == nil ? CoreCopy.languageModelKeepsText : nil
        case let .llm(id):
            let name = store.settings.providers.first { $0.id == id }?.name ?? id.value
            return "This mode sends text to \(name). Audio stays on this Mac."
        }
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
        SheetPage("Try \(mode.name)") {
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
                }.scrollerInMargin(Space.gap).frame(maxHeight: LayoutSize.textArea).padding(Space.gap).card()
                if let fallback = result.fallback { Text("Used rules only. \(fallback)").muted() }
            }
            if let message { Label(message, systemImage: "exclamationmark.triangle").foregroundStyle(Onset.danger) }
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
