import InflectCore
import SwiftUI

// The servers with tools that the user connected to Buddy, by an address or a command (MCP). The engine keeps them,
// with their keys in the Keychain, and asks them.

/// The connected ones on the Buddy page, and a way to add one.
struct ToolsGroup: View {
    @Environment(Store.self) private var store
    /// Opens the sheet of one, or of a new one.
    let open: (String?) -> Void

    var body: some View {
        CardGroup("Tools", about: about) {
            ForEach(store.tools) { tool in
                row(tool)
                Rule(inset: Space.row + LayoutSize.appIcon + Space.gap)
            }
            SettingRow(store.tools.isEmpty ? "No tools yet" : "Another one") {
                Button("Add a tool…") { open(nil) }.accessibilityIdentifier("helper.tools")
            }
        }
    }

    private var about: String {
        let service = store.settings.answersWith?.name ?? "your service"
        return "With a tool Buddy can look up more, such as flights. It gets only the words that \(service) writes for it, and \(service) reads what it answers."
    }

    private func row(_ tool: FfiToolServer) -> some View {
        HStack(spacing: Space.gap) {
            AppIcon(bundleId: nil, symbol: "wrench.and.screwdriver.fill")
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(verbatim: tool.name).font(Type.label.weight(DesignTokens.TypeWeight.medium)).lineLimit(1)
                Text(verbatim: tool.line).font(Type.body).muted().lineLimit(2)
            }.fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading)
            Button(CoreCopy.serviceManage) { open(tool.id) }.buttonStyle(.quiet).fixedSize()
                .accessibilityLabel("\(CoreCopy.serviceManage) \(tool.name)")
            Toggle(tool.name, isOn: Binding(get: { tool.isOn }, set: { store.change(tool, isOn: $0) })).labelsHidden()
                .accessibilityIdentifier("helper.tools." + tool.id)
        }.padding(.horizontal, Space.row).padding(.vertical, Space.inset)
            .frame(minHeight: LayoutSize.settingRowHelp)
    }
}

extension Store {
    func change(_ tool: FfiToolServer, isOn: Bool? = nil, allowed: [String]? = nil) {
        perform { try $0.changeTool(tool.id, isOn: isOn ?? tool.isOn, allowed: allowed ?? tool.allowed) }
    }
}

/// Connects a server, and then shows its tools: which ones Buddy may use, a test, and Remove.
struct ToolSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    /// The connected one. Nil until there is one.
    @State var id: String?
    @State private var reach = ""
    @State private var name = ""
    @State private var key = ""
    @State private var keyName = ""
    @State private var advanced = false
    @State private var asking: Task<Void, Never>?
    @State private var found: FfiToolLook?
    @State private var removing = false

    /// `found`: what it answered already, for a picture.
    init(id: String?, reach: String = "", found: FfiToolLook? = nil) {
        _id = State(initialValue: id)
        _reach = State(initialValue: reach)
        _found = State(initialValue: found)
    }

    private var tool: FfiToolServer? { store.tools.first { $0.id == id } }

    var body: some View {
        Group {
            if let tool { connected(tool) } else { editor }
        }
        .motion(id)
        .motion(found)
        .onExitCommand { dismiss() }
        .onAppear { if let id, found == nil { ask { try await $0.testTool(id) } } }
        // What was not connected yet is not connected later either.
        .onDisappear { asking?.cancel() }
    }

    // A new one.

    private var typed: String { reach.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var isCommand: Bool { !typed.isEmpty && !typed.lowercased().hasPrefix("http") }

    private var editor: some View {
        SheetPage("Add a tool") {
            Text("Paste the address of an MCP server, or the command that starts one. The page of its maker has it.")
                .muted().fixedSize(horizontal: false, vertical: true)
            LineField("Address or command", text: $reach, example: "https://example.com/mcp").labeled("Address or command")
            if isCommand {
                Label("Onset runs this command on your Mac, with your rights. Use it only if you trust its maker.", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(Onset.warning).fixedSize(horizontal: false, vertical: true)
            }
            LineField("Name", text: $name, example: "Optional").labeled("Name")
            KeyField(key: $key, keeps: false)
            Text("Leave it empty if the tool needs none. It stays in your Keychain, and only this tool gets it.")
                .muted().fixedSize(horizontal: false, vertical: true)
            if isCommand {
                if !key.isEmpty { keyField("Variable for the key", example: "API_KEY") }
            } else {
                DisclosureGroup(CoreCopy.serviceAdvanced, isExpanded: $advanced) {
                    keyField("Header for the key", example: "Authorization").padding(.top, Space.small)
                }
            }
            if let trouble = found?.trouble { Text(verbatim: trouble).foregroundStyle(Onset.danger).fixedSize(horizontal: false, vertical: true) }
        } buttons: {
            if asking != nil {
                ProgressView().controlSize(.small)
                Text("Asking for its tools…").muted()
            }
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button(CoreCopy.serviceConnect, action: connect).buttonStyle(.main).keyboardShortcut(.defaultAction)
                .disabled(typed.isEmpty || asking != nil)
        }.onChange(of: [reach, key, keyName]) { found = nil }
    }

    private func keyField(_ label: String, example: String) -> some View {
        LineField(label, text: $keyName, example: example).labeled(label)
    }

    /// Only a server that answers is connected. Those of its tools that Buddy can use are on at once.
    private func connect() {
        let new = FfiNewTool(name: name, reach: typed, keyName: keyName, key: key)
        ask { try await $0.lookAtTool(new) } then: { look in
            guard look.trouble == nil else { return }
            store.perform { id = try $0.addTool(new, allowed: look.tools.filter(\.canUse).map(\.name)) }
            if id != nil { key = "" }
        }
    }

    private func ask(_ question: @escaping (any EngineClient) async throws -> FfiToolLook, then: @escaping (FfiToolLook) -> Void = { _ in }) {
        asking?.cancel()
        found = nil
        asking = Task {
            var look: FfiToolLook
            do { look = try await question(store.engine) } catch { look = FfiToolLook(trouble: error.userMessage, tools: []) }
            if Task.isCancelled { return }
            asking = nil
            found = look
            then(look)
        }
    }

    // A connected one.

    private func connected(_ tool: FfiToolServer) -> some View {
        SheetPage(tool.name) {
            HStack(alignment: .firstTextBaseline, spacing: Space.small) {
                Text(verbatim: tool.place).muted().lineLimit(2).truncationMode(.middle).textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Button(asking == nil ? "Test" : CoreCopy.serviceTesting) { ask { try await $0.testTool(tool.id) } }
                    .disabled(asking != nil).fixedSize()
            }
            if let trouble = found?.trouble {
                Label { Text(verbatim: trouble).textSelection(.enabled) } icon: { Image(systemName: "exclamationmark.triangle") }
                    .foregroundStyle(Onset.danger).fixedSize(horizontal: false, vertical: true)
            } else if let rows = found?.tools {
                tools(rows, of: tool)
            } else {
                HStack(spacing: Space.small) {
                    ProgressView().controlSize(.small)
                    Text("Asking for its tools…").muted()
                }
            }
        } buttons: {
            Button("Remove…", systemImage: "minus.circle", role: .destructive) { removing = true }
                .buttonStyle(.quiet).padding(.leading, -Space.gap)
            Spacer()
            Button("Done") { dismiss() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
        }
        .confirmationDialog("Remove \(tool.name)?", isPresented: $removing) {
            Button("Remove", systemImage: "minus.circle", role: .destructive) {
                if store.perform({ try $0.removeTool(tool.id) }) { dismiss() }
            }
        } message: { Text("Buddy forgets it, and its key leaves your Keychain.") }
    }

    @ViewBuilder private func tools(_ rows: [FfiToolRow], of tool: FfiToolServer) -> some View {
        // Those that Buddy can use come first.
        let rows = rows.filter(\.canUse) + rows.filter { !$0.canUse }
        Text("Buddy may use").groupName()
        ScrollView {
            Card {
                ForEach(rows) { row in
                    if row.id != rows.first?.id { Rule() }
                    SettingRow(row.title, help: help(row)) {
                        Toggle(row.title, isOn: Binding(get: { row.canUse && tool.allowed.contains(row.name) }, set: { on in
                            store.change(tool, allowed: tool.allowed.filter { $0 != row.name } + (on ? [row.name] : []))
                        })).accessibilityIdentifier("helper.tools." + row.name)
                    }.disabled(!row.canUse)
                }
            }
        }.scrollerInMargin(Space.menu).frame(maxHeight: LayoutSize.sheetList).fixedSize(horizontal: false, vertical: true)
        if rows.contains(where: { !$0.canUse }) {
            Text("Buddy cannot use the others.").muted().fixedSize(horizontal: false, vertical: true)
        }
    }

    /// What it does, and that he asks before it.
    private func help(_ row: FfiToolRow) -> String? {
        let words = [row.about, row.asks ? CoreCopy.toolAsks : ""].filter { !$0.isEmpty }.joined(separator: " ")
        return words.isEmpty ? nil : words
    }
}
