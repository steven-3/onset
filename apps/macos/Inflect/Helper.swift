import InflectCore
import SwiftUI

/// The threads that wait for the user, in the menu bar popover. A click opens the thread. It leaves by
/// itself once somebody answered.
struct WaitingThreads: View {
    @Environment(Store.self) private var store
    @State private var hover: String?
    let items: [HelperItem]
    let most: Int

    var body: some View {
        let shown = items.prefix(most)
        VStack(alignment: .leading, spacing: Space.small) {
            HStack(spacing: Space.small) {
                Text(CoreCopy.helperWaiting).groupName()
                Spacer()
                if items.count > shown.count {
                    Text(helperMore(count: UInt64(items.count - shown.count))).font(Type.body).muted()
                }
            }.padding(.horizontal, Space.unit)
            Card {
                ForEach(shown, id: \.id) { item in
                    if item.id != shown.first?.id { Rule() }
                    row(item)
                }
            }
        }
    }

    private func row(_ item: HelperItem) -> some View {
        let points = hover == item.id
        let time = Date(timeIntervalSince1970: Double(item.time) / 1000).formatted(date: .omitted, time: .shortened)
        return Button { store.askHelper(.open(item.id)) } label: {
            HStack(spacing: Space.inset) {
                VStack(alignment: .leading, spacing: Space.optical) {
                    Text(verbatim: item.title).lineLimit(1)
                    if !item.line.isEmpty { Text(verbatim: item.line).lineLimit(1).muted() }
                }.frame(maxWidth: .infinity, alignment: .leading)
                Text(time).monospacedDigit().muted().fixedSize().opacity(points ? 0 : 1)
                    .overlay(alignment: .trailing) {
                        Image(systemName: "arrow.up.forward").foregroundStyle(Onset.secondary).opacity(points ? 1 : 0)
                    }
            }.font(Type.body).padding(.horizontal, Space.gap).padding(.vertical, Space.small).frame(minHeight: Space.setup)
                .contentShape(Rectangle())
        }.buttonStyle(.row)
            .onHover { inside in
                if inside { hover = item.id } else if hover == item.id { hover = nil }
            }
            .motion(points, curve: Motion.pointer)
            .accessibilityElement(children: .ignore)
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel(Text(verbatim: "\(item.title) \(CoreCopy.helperWaits). \(item.line)"))
            .accessibilityHint(CoreCopy.helperOpen)
            .help(Text(verbatim: [item.place, item.title, item.line].filter { !$0.isEmpty }.joined(separator: "\n")))
    }
}

extension HelperMark {
    var symbol: String {
        switch self {
        case .waiting: "questionmark.bubble"
        case .finished: "checkmark"
        case .failed: "exclamationmark.circle"
        case .event: "calendar"
        case .flight: "airplane"
        case .evening: "moon"
        case .reminder: "bell"
        case .off: "bell.slash"
        case .asking: "ellipsis.bubble"
        case .answer: "text.bubble"
        case .shot: "camera.viewfinder"
        case .list: "list.bullet"
        case .hint: "info.circle"
        }
    }
}

/// The next events and reminders, in the menu bar popover. A click opens one in its own app, or joins
/// a call that starts.
struct ComingUp: View {
    @Environment(Store.self) private var store
    @State private var hover: String?
    let items: [AgendaItem]

    var body: some View {
        VStack(alignment: .leading, spacing: Space.small) {
            Text(CoreCopy.agendaComing).groupName().padding(.horizontal, Space.unit)
            Card {
                ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                    if index > 0 { Rule() }
                    row(item, "\(index) \(item.id)")
                }
            }
        }
    }

    private func row(_ item: AgendaItem, _ id: String) -> some View {
        let points = hover == id
        return Button { store.askHelper(.openItem(item.id, joins: item.joins)) } label: {
            HStack(spacing: Space.inset) {
                Image(systemName: item.mark.symbol).frame(width: LayoutSize.appIconSmall).muted()
                Text(verbatim: item.title).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                Text(item.when).monospacedDigit().muted().fixedSize().opacity(points ? 0 : 1)
                    .overlay(alignment: .trailing) {
                        Image(systemName: item.joins ? "video" : "arrow.up.forward").foregroundStyle(Onset.secondary).opacity(points ? 1 : 0)
                    }
            }.font(Type.body).padding(.horizontal, Space.gap).frame(height: Space.setup).contentShape(Rectangle())
        }.buttonStyle(.row)
            .onHover { inside in
                if inside { hover = id } else if hover == id { hover = nil }
            }
            .motion(points, curve: Motion.pointer)
            .accessibilityElement(children: .ignore)
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel(Text(verbatim: "\(item.title), \(item.when)"))
            .accessibilityHint(item.joins ? CoreCopy.agendaJoin : CoreCopy.helperOpen)
            .help(Text(verbatim: item.title))
    }
}

struct BuddyPage: View {
    @Environment(Store.self) private var store
    @State private var connecting = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PageHeader("Blood Buddy")
            ScrollView {
                VStack(alignment: .leading, spacing: Space.section) {
                    CardGroup("Connections") {
                        let items = connections
                        ForEach(items) { item in
                            if item.id != items.first?.id { Rule(inset: Space.row + LayoutSize.appIcon + Space.gap) }
                            ConnectionRow(item: item)
                        }
                    }
                    TalkGroup()
                    if store.settings.helper.calendar || store.settings.helper.reminders {
                        agenda
                    }
                    if !store.helper.view.machines.isEmpty { HelperGroup() }
                }.padding(.top, Space.inset).padding(.bottom, Space.section)
            }.scrollerInMargin()
        }
        .sheet(isPresented: $connecting) { HelperSheet() }
        .onAppear(perform: look)
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in look() }
    }

    private func look() {
        if store.settings.helper.calendar || store.settings.helper.reminders { store.askHelper(.look) }
    }

    private var connections: [BuddyConnection] {
        [machines, source("helper.calendar", .calendar, \.calendar, store.helper.calendar),
         source("helper.reminders", .reminders, \.reminders, store.helper.reminders)]
    }

    private var machines: BuddyConnection {
        let name = SettingMeta.groupLabel("helper.waiting")
        let helper = store.helper
        let id = "t3_code"
        guard helper.support == .ready else {
            return BuddyConnection(id: id, name: name, state: .unavailable,
                                   line: helper.support == .oldSystem ? CoreCopy.helperOldSystem : CoreCopy.helperNotBuilt)
        }
        let connected = helper.view.machines.map(\.name)
        let line = connected.isEmpty ? CoreCopy.helperAbout : connected.formatted(.list(type: .and))
        return BuddyConnection(id: id, name: name, state: connected.isEmpty ? .off : .on,
                               line: helper.view.notRevoked ? CoreCopy.helperNotRevoked : line,
                               action: .init(label: connected.isEmpty ? CoreCopy.helperConnect : CoreCopy.helperConnectAnother,
                                             identifier: "helper.servers", perform: { connecting = true }))
    }

    private func source(_ id: String, _ kind: AgendaKind, _ path: WritableKeyPath<HelperChoice, Bool>,
                        _ access: AgendaAccess?) -> BuddyConnection {
        let on = store.settings.helper[keyPath: path]
        let trouble = on ? kind.trouble(access) : nil
        func set(_ value: Bool) {
            store.update { $0.helper[keyPath: path] = value }
            if value { store.askHelper(.allow(kind)) }
        }
        let state: BuddyConnection.State
        let action: BuddyConnection.Action
        if !on {
            state = .off
            action = .init(label: CoreCopy.serviceConnect, identifier: id, perform: { set(true) })
        } else if access == nil || access == .asking {
            state = .connecting
            action = .init(label: CoreCopy.serviceDisconnect, identifier: id, destructive: true, perform: { set(false) })
        } else if access == .unasked {
            state = .needsYou
            action = .init(label: CoreCopy.agendaAllow, identifier: id, perform: { store.askHelper(.allow(kind)) })
        } else if access == .refused || access == .limited, let page = kind.systemSettings {
            state = .needsYou
            action = .init(label: CoreCopy.agendaSystemSettings, identifier: id, perform: { NSWorkspace.shared.open(page) })
        } else {
            state = .on
            action = .init(label: CoreCopy.serviceDisconnect, identifier: id, destructive: true, perform: { set(false) })
        }
        return BuddyConnection(id: kind == .calendar ? "calendar" : "reminders", name: SettingMeta.label(id),
                               state: state, line: trouble ?? SettingMeta.help(id), action: action,
                               disconnect: state == .needsYou ? { set(false) } : nil)
    }

    private var agenda: some View {
        let helper = store.settings.helper
        return CardGroup(SettingMeta.groupLabel("helper.calendar"), about: CoreCopy.agendaAbout) {
            if helper.calendar {
                SettingToggle("helper.events", store.binding(\.helper.events))
                Rule()
                SettingToggle("helper.flights", plain: true, store.binding(\.helper.flights))
                Rule()
                SettingToggle("helper.evening", plain: true, store.binding(\.helper.evening))
            }
            if helper.reminders {
                if helper.calendar { Rule() }
                SettingToggle("helper.due", plain: true, store.binding(\.helper.due))
                Rule()
                SettingToggle("helper.today", plain: true, store.binding(\.helper.today))
            }
        }
    }
}

private struct BuddyConnection: Identifiable {
    enum State { case unavailable, off, connecting, on, needsYou }
    struct Action {
        let label: String
        let identifier: String
        var destructive = false
        let perform: () -> Void
    }
    let id: String
    let name: String
    let state: State
    let line: String
    var action: Action?
    var disconnect: (() -> Void)?

    var bundleId: String? {
        switch id {
        case "t3_code": "com.t3tools.t3code"
        case "claude_code": "com.anthropic.claudefordesktop"
        case "codex": "com.openai.codex"
        case "grok": "ai.x.grok"
        case "calendar": "com.apple.iCal"
        case "reminders": "com.apple.reminders"
        default: nil
        }
    }
}

private struct ConnectionRow: View {
    let item: BuddyConnection

    var body: some View {
        HStack(spacing: Space.gap) {
            AppIcon(bundleId: item.bundleId)
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(item.name).font(Type.label.weight(DesignTokens.TypeWeight.medium))
                HStack(alignment: .firstTextBaseline, spacing: Space.tight) {
                    if item.state == .connecting {
                        ProgressView().controlSize(.small)
                    } else if item.state == .needsYou {
                        Image(systemName: "exclamationmark.triangle").foregroundStyle(Onset.warning)
                    }
                    Text(item.line).font(Type.body).muted().fixedSize(horizontal: false, vertical: true)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
            if let action = item.action {
                Group {
                    if item.state == .on {
                        Menu {
                            if action.destructive {
                                Button(action.label, systemImage: "minus.circle", role: .destructive, action: action.perform)
                            } else {
                                Button(action.label, action: action.perform)
                            }
                        } label: {
                            Label(CoreCopy.serviceConnected, systemImage: "checkmark")
                        }.menuStyle(.button).menuIndicator(.hidden).buttonStyle(.other)
                    } else if action.destructive {
                        Button(action.label, systemImage: "minus.circle", role: .destructive, action: action.perform)
                    } else if let disconnect = item.disconnect {
                        Button(action.label, action: action.perform)
                            .contextMenu {
                                Button(CoreCopy.serviceDisconnect, systemImage: "minus.circle", role: .destructive, action: disconnect)
                            }
                            .accessibilityAction(named: Text(CoreCopy.serviceDisconnect), disconnect)
                    } else {
                        Button(action.label, action: action.perform)
                    }
                }
                .accessibilityIdentifier(action.identifier).fixedSize()
                .accessibilityLabel("\(item.state == .on ? CoreCopy.serviceConnected : action.label) \(item.name)")
            }
        }.padding(.horizontal, Space.row).padding(.vertical, Space.inset)
            .frame(minHeight: LayoutSize.settingRowHelp)
    }
}

private extension AgendaKind {
    func trouble(_ access: AgendaAccess?) -> String? {
        switch access {
        case .granted, nil: nil
        case .asking: CoreCopy.agendaAsking
        case .unasked: self == .calendar ? CoreCopy.agendaCalendarUnasked : CoreCopy.agendaRemindersUnasked
        case .limited: CoreCopy.agendaCalendarLimited
        case .refused: self == .calendar ? CoreCopy.agendaCalendarRefused : CoreCopy.agendaRemindersRefused
        }
    }

    var systemSettings: URL? {
        URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_" + (self == .calendar ? "Calendars" : "Reminders"))
    }
}

/// Talking to Buddy: its shortcut, and which service answers what is no command.
struct TalkGroup: View {
    @Environment(Store.self) private var store

    var body: some View {
        CardGroup(SettingMeta.groupLabel("helper.talk")) {
            SettingToggle("helper.talk", store.binding(\.helper.talk))
            Rule()
            // Also while it is off, so that keys another shortcut has can be changed first.
            ShortcutRow(use: .talk)
            Rule()
            answers
        }
    }

    @ViewBuilder private var answers: some View {
        let id = "helper.answers"
        let services = store.settings.providers.filter(\.isAService)
        let chosen = services.first { $0.id == store.settings.helper.answers }
        // With one service the switch names it. With several the menu does.
        let named = chosen ?? (services.count == 1 ? services[0] : nil)
        let consent = named.map { answersConsent(service: $0.name) + ($0.id == .chatgpt ? " " + CoreCopy.chatgptPlanLimits : "") }
        SettingRow(named.map { answersWith(service: $0.name) } ?? SettingMeta.label(id),
                   help: consent ?? (services.isEmpty ? CoreCopy.answersAbout : SettingMeta.help(id))) {
            if services.isEmpty {
                Button(CoreCopy.answersConnect) { store.openLanguageModels() }.accessibilityIdentifier(id)
            } else if services.count == 1, let only = named {
                Toggle(answersWith(service: only.name), isOn: Binding(
                    get: { chosen != nil }, set: { on in store.update { $0.helper.answers = on ? only.id : nil } }))
                    .disabled(!store.settings.helper.talk).accessibilityIdentifier(id)
            } else {
                MenuButton(SettingMeta.label(id), value: chosen?.name ?? CoreCopy.fixSlipsOff) {
                    Picker(SettingMeta.label(id), selection: store.binding(\.helper.answers)) {
                        Text(CoreCopy.fixSlipsOff).tag(ProviderId?.none)
                        ForEach(services) { Text($0.name).tag(Optional($0.id)) }
                    }.pickerStyle(.inline)
                }.disabled(!store.settings.helper.talk).accessibilityIdentifier(id)
            }
        }
    }
}

/// T3 Code in Buddy: the connected machines, and which alerts they give.
struct HelperGroup: View {
    @Environment(Store.self) private var store
    @State private var again: HelperMachine?
    @State private var leaving: HelperMachine?

    var body: some View {
        let helper = store.helper
        let machines = helper.view.machines
        CardGroup(SettingMeta.groupLabel("helper.waiting"), about: CoreCopy.helperAbout) {
            ForEach(machines, id: \.server) { machine in
                row(machine)
                Rule()
            }
            SettingToggle("helper.waiting", store.binding(\.helper.waiting))
            Rule()
            SettingToggle("helper.finished", plain: true, store.binding(\.helper.finished))
            Rule()
            SettingToggle("helper.failed", plain: true, store.binding(\.helper.failed))
        }
        .motion(machines)
        .sheet(item: $again) { HelperSheet(address: $0.server) }
        .confirmationDialog(serviceDisconnectQuestion(name: leaving?.name ?? ""),
                            isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } }), presenting: leaving) { machine in
            Button(CoreCopy.serviceDisconnect, systemImage: "minus.circle", role: .destructive) { store.askHelper(.disconnect(machine.server)) }
        } message: { _ in Text(CoreCopy.helperDisconnectAbout) }
    }

    private func row(_ machine: HelperMachine) -> some View {
        HStack(spacing: Space.inset) {
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(verbatim: machine.name).font(Type.label).lineLimit(1)
                HStack(alignment: .firstTextBaseline, spacing: Space.tight) {
                    if machine.trouble {
                        Image(systemName: "exclamationmark.triangle").foregroundStyle(Onset.warning).accessibilityHidden(true)
                    }
                    Text(verbatim: machine.line).font(Type.body).muted()
                }
            }.fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: Space.small)
            if machine.needsSignIn { Button(CoreCopy.helperSignInAgain) { again = machine }.fixedSize() }
            Button(CoreCopy.serviceDisconnect, systemImage: "minus.circle", role: .destructive) { leaving = machine }.buttonStyle(.quiet).fixedSize()
                .padding(.trailing, -Space.gap)
                .accessibilityLabel("\(CoreCopy.serviceDisconnect) \(machine.name)")
        }.padding(.horizontal, Space.row).padding(.vertical, Space.inset)
            .frame(maxWidth: .infinity, minHeight: LayoutSize.settingRowHelp)
    }
}

extension HelperMachine: @retroactive Identifiable { public var id: String { server } }

/// Connects a machine: its address, then the browser, then its name.
struct HelperSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State var address = ""

    private var given: String { address.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        let attempt = store.helper.view.attempt
        SheetPage(CoreCopy.helperConnectTitle) {
            switch attempt {
            case .asking: waiting(CoreCopy.helperAsking, nil)
            case .inBrowser: waiting(CoreCopy.helperInBrowser, CoreCopy.helperInBrowserAbout)
            case .done(let name):
                Label { Text(verbatim: helperConnected(name: name)) } icon: {
                    Image(systemName: "checkmark").foregroundStyle(Onset.success)
                }.font(Type.label)
                Text(CoreCopy.helperAbout).muted().fixedSize(horizontal: false, vertical: true)
            case .refused, nil:
                Text(CoreCopy.helperAddressAbout).muted().fixedSize(horizontal: false, vertical: true)
                LineField(CoreCopy.helperAddress, text: $address, example: CoreCopy.helperAddressExample)
                    .labeled(CoreCopy.helperAddress).onSubmit(connect)
                if case .refused(let why) = attempt {
                    Text(why).foregroundStyle(Onset.danger).fixedSize(horizontal: false, vertical: true)
                }
            }
        } buttons: {
            Spacer()
            switch attempt {
            case .asking, .inBrowser:
                Button("Cancel") { store.askHelper(.stopConnecting) }.keyboardShortcut(.cancelAction)
            case .done:
                Button("Done") { dismiss() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
            case .refused, nil:
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(CoreCopy.serviceConnect, action: connect).buttonStyle(.main).keyboardShortcut(.defaultAction)
                    .disabled(given.isEmpty)
            }
        }
        .motion(attempt)
        .onDisappear { store.askHelper(.stopConnecting) }
    }

    private func waiting(_ title: String, _ about: String?) -> some View {
        HStack(alignment: .top, spacing: Space.gap) {
            ProgressView().controlSize(.small)
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(title).font(Type.label)
                if let about { Text(about).muted().fixedSize(horizontal: false, vertical: true) }
            }
        }
    }

    private func connect() {
        if !given.isEmpty { store.askHelper(.connect(given)) }
    }
}
