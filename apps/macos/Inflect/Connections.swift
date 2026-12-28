import AppKit
import SwiftUI
import InflectCore

// The rows of the Buddy page come from the engine (`HelperState.connections`). This is what their buttons do.

extension FfiConnection: @retroactive Identifiable {}

/// What a row needs from the page before Onset can go on.
enum ConnectionSheet: Hashable, Identifiable {
    /// `HelperSheet`, with this address in it.
    case t3Code(address: String)
    /// The machines of T3 Code.
    case machines
    /// The key of a service, or its settings. `answers`: once connected it answers questions.
    case service(ProviderPreset, answers: Bool)
    /// The key of the web search.
    case search
    /// A server with tools, by its id, or a new one.
    case tool(String?)

    var id: Self { self }
}

extension Store {
    /// The button of a row. Answers with the sheet that the page then opens, if there is one.
    func act(on row: FfiConnection) -> ConnectionSheet? {
        guard let step = row.action?.step else { return nil }
        switch (row.id, step) {
        case ("t3_code", .connect): return .t3Code(address: "")
        case ("t3_code", .signIn(let server)): return .t3Code(address: server)
        case ("t3_code", _): return .machines
        case ("claude_code", .disconnect), ("codex", .disconnect): askHelper(.disconnectAgent(row.id))
        case ("claude_code", _), ("codex", _): askHelper(.connectAgent(row.id))
        case ("grok", _): return ProviderPreset.presets.first { $0.id == .grok }.map {
            // Whoever connects it here wants to ask it. A service that was chosen before stays.
            .service($0, answers: service($0) == nil && settings.answersWith == nil && settings.helper.talk)
        }
        case ("web_search", _): return .search
        case ("calendar", _): act(.calendar, \.calendar, step)
        case ("reminders", _): act(.reminders, \.reminders, step)
        default: break
        }
        return nil
    }

    /// macOS asks at this click, and at no other time.
    private func act(_ kind: AgendaKind, _ path: WritableKeyPath<HelperChoice, Bool>, _ step: FfiConnectionStep) {
        switch step {
        case .connect:
            update { $0.helper[keyPath: path] = true }
            askHelper(.allow(kind))
        case .disconnect: update { $0.helper[keyPath: path] = false }
        case .allow: askHelper(.allow(kind))
        case .systemSettings: if let page = kind.systemSettings { NSWorkspace.shared.open(page) }
        case .manage, .signIn: break
        }
    }
}

/// The key of the web search for questions, a test of it, and Disconnect.
struct SearchSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    var example: ConnectionVerdict?
    @State private var key = ""
    @State private var problem: String?
    @State private var disconnecting = false
    /// A test is about the key it was made with.
    @State private var edition = 0

    private var connected: Bool { store.settings.helper.webSearch != nil }

    var body: some View {
        SheetPage(CoreCopy.connectionSearch) {
            if connected { ConnectedAccount(email: "Parallel") }
            Text(CoreCopy.searchKeyAbout).muted().fixedSize(horizontal: false, vertical: true)
            KeyField(key: $key, keeps: connected)
            if let page = URL(string: CoreCopy.searchKeyPage) {
                Link("\(CoreCopy.searchGetKey) ↗", destination: page).buttonStyle(.textLink)
            }
            if connected {
                Card {
                    ConnectionTest(idle: key.isEmpty ? CoreCopy.searchTestAbout : CoreCopy.serviceTestSaveFirst, blocked: !key.isEmpty,
                                   result: edition == 0 ? example : nil, ask: test).id(edition)
                }
            }
            if let problem { Text(problem).foregroundStyle(Onset.danger) }
        } buttons: {
            if connected {
                Button(CoreCopy.serviceDisconnect + "…", systemImage: "minus.circle", role: .destructive) { disconnecting = true }
                    .buttonStyle(.quiet).padding(.leading, -Space.gap)
            }
            Spacer()
            if connected && key.isEmpty {
                Button("Done") { dismiss() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
            } else {
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(connected ? "Save" : CoreCopy.serviceConnect, action: save).buttonStyle(.main).keyboardShortcut(.defaultAction)
            }
        }
        .motion(connected)
        .onChange(of: key) {
            edition += 1
            if !key.isEmpty { problem = nil }
        }
        .onExitCommand { dismiss() }
        .confirmationDialog(serviceDisconnectQuestion(name: "Parallel"), isPresented: $disconnecting) {
            Button(CoreCopy.serviceDisconnect, systemImage: "minus.circle", role: .destructive) {
                if store.perform({ try $0.disconnectSearch() }) {
                    store.askHelper(.searchKey(.fine))
                    dismiss()
                }
            }
        } message: { Text(CoreCopy.searchDisconnectAbout) }
    }

    private func save() {
        if key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            problem = CoreCopy.serviceNeedsKey
        } else if store.perform({ try $0.connectSearch(key: key) }) {
            key = ""
            store.askHelper(.searchKey(.fine))
        }
    }

    /// The row says it too when the key does not work.
    private func test(_ engine: any EngineClient) async throws -> ConnectionVerdict {
        let verdict = try await engine.testSearch()
        switch verdict {
        case .works: store.askHelper(.searchKey(.fine))
        case .badKey: store.askHelper(.searchKey(.refused))
        case .wrongModel, .unreachable, .notAvailable: break
        }
        return verdict
    }
}

extension HelperState.Support {
    nonisolated var record: FfiHelperSupport {
        switch self {
        case .ready: .ready
        case .oldSystem: .oldSystem
        case .notBuilt: .notBuilt
        }
    }
}

extension AgendaAccess {
    nonisolated var record: FfiAgendaAccess {
        switch self {
        case .unasked: .unasked
        case .asking: .asking
        case .granted: .granted
        case .limited: .limited
        case .refused: .refused
        }
    }
}
