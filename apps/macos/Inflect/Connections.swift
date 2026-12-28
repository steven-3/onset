import AppKit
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
