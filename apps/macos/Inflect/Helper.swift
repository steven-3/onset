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
        let source = Buddy.Source.connection(of: item.id)
        let time = Date(timeIntervalSince1970: Double(item.time) / 1000).formatted(date: .omitted, time: .shortened)
        return Button { store.askHelper(.open(item.id)) } label: {
            HStack(spacing: Space.inset) {
                AppIcon(bundleId: Buddy.Source.bundleId(source), symbol: Buddy.Source.symbol(source), size: DesignTokens.Bar.buddySource)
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
            .accessibilityLabel(Text(verbatim: "\(item.title) \(CoreCopy.helperWaits). \(item.line) \(Buddy.Source.named(source)?.name ?? "")"))
            .accessibilityHint(CoreCopy.helperOpen)
            .contextMenu {
                if let threads = store.helper.threads, threads.answerable.contains(item.id) {
                    Button(threads.answer) { store.askHelper(.thread(.answer(item.id))) }
                }
            }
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
        case .timer: "timer"
        case .app: "app.badge"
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
    @State private var sheet: ConnectionSheet?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: Space.card) {
                BuddyPortrait()
                VStack(alignment: .leading, spacing: Space.optical) {
                    Text(CoreCopy.buddyName).font(Type.page).tracking(DesignTokens.TypeSize.trackingPage * TypeSize.page)
                        .accessibilityAddTraits(.isHeader)
                    Text(nextStep).font(Type.body).muted().fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: Space.small)
                if !store.settings.helper.talk {
                    Button("Turn on Buddy") { store.update { $0.helper.talk = true } }.buttonStyle(.main)
                }
            }.padding(.top, Space.row).frame(height: LayoutSize.header)
            ScrollView {
                VStack(alignment: .leading, spacing: Space.section) {
                    VStack(alignment: .leading, spacing: Space.small) {
                        TalkGroup()
                        if store.settings.helper.talk {
                            Text(chatHint(shortcut: store.settings.helper.talkShortcut.display)).font(Type.body).muted()
                                .fixedSize(horizontal: false, vertical: true).padding(.leading, Space.unit)
                        }
                    }
                    Text(store.helper.view.machines.isEmpty && !hasAgent ? "Try asking “What’s next?”, “What’s on tomorrow?” or “What’s still open?”"
                         : hasAgent ? "Try asking “What’s next?”, “What are my agents doing?” or “Is Claude done?”"
                         : "Try asking “What’s next?”, “What are my agents doing?” or “What did the login thread do?”")
                        .font(Type.body).muted().padding(.leading, Space.unit)
                    VStack(alignment: .leading, spacing: Space.small) {
                        let missing = connections.filter(isMissing)
                        let items = connections.filter { !isMissing($0) }
                        CardGroup("Connections") {
                            ForEach(items) { item in
                                if item.id != items.first?.id { Rule(inset: Space.row + LayoutSize.appIcon + Space.gap) }
                                ConnectionRow(item: item) { sheet = store.act(on: item) }
                            }
                        }
                        if !missing.isEmpty {
                            Text(connectionsMissing(names: missing.map(\.name))).font(Type.body).muted()
                                .fixedSize(horizontal: false, vertical: true).padding(.leading, Space.unit)
                        }
                    }
                    ToolsGroup { sheet = .tool($0) }
                    GuestsGroup()
                    if store.settings.helper.calendar || store.settings.helper.reminders {
                        agenda
                    }
                    if store.settings.helper.talk { ShownGroup() }
                    if !store.helper.view.machines.isEmpty || hasAgent { HelperGroup() }
                }.padding(.top, Space.inset).padding(.bottom, Space.section)
            }.scrollerInMargin()
        }
        .sheet(item: $sheet) { stage in
            switch stage {
            case .service(let preset, let answers): ServiceSheet(preset: preset, saved: store.service(preset), answers: answers)
            case .t3Code(let address): HelperSheet(address: address)
            case .machines: MachineSheet()
            case .search: SearchSheet()
            case .tool(let id): ToolSheet(id: id)
            }
        }
        .onAppear(perform: look)
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in look() }
    }

    /// What is missing next, and once nothing is, how to ask.
    private var nextStep: String {
        let helper = store.settings.helper
        let shortcut = helper.talkShortcut.display
        if !helper.talk { return "Hold \(shortcut) anywhere to ask about your day, set a reminder or take a screenshot." }
        if store.settings.answersWith == nil { return askHint(shortcut: shortcut) + ". Next, choose who answers your questions." }
        return "Hold \(shortcut) and ask anything."
    }

    private var hasAgent: Bool {
        store.helper.connections.contains { ["claude_code", "codex"].contains($0.id) && $0.action?.step == .disconnect }
    }

    /// Its program is not on this Mac, so there is nothing to connect. While the helper itself cannot
    /// run, the rows stay and say why.
    private func isMissing(_ item: FfiConnection) -> Bool { item.state == .notInstalled && store.helper.support == .ready }

    private func look() {
        // Claude Code may have come to this Mac since.
        store.askHelper(.look)
    }

    /// Blood owns the copy, order, and actions. The Rust engine and the demo still
    /// send separate machine and access records, with no connection list.
    private var connections: [FfiConnection] {
        let helper = store.helper
        if !helper.connections.isEmpty { return helper.connections }
        return [source("calendar", .calendar, helper.calendar), source("reminders", .reminders, helper.reminders), machines]
    }

    private var machines: FfiConnection {
        let name = SettingMeta.groupLabel("helper.waiting")
        let helper = store.helper
        let id = "t3_code"
        guard helper.support == .ready else {
            return FfiConnection(id: id, name: name, state: .notInstalled,
                                 line: helper.support == .oldSystem ? CoreCopy.helperOldSystem : CoreCopy.helperNotBuilt, action: nil)
        }
        if let machine = helper.view.machines.first(where: \.needsSignIn) {
            return FfiConnection(id: id, name: name, state: .needsYou, line: machine.line,
                                 action: .init(step: .signIn(server: machine.server), label: CoreCopy.helperSignInAgain))
        }
        if let machine = helper.view.machines.first {
            return FfiConnection(id: id, name: name, state: machine.trouble ? .needsYou : .on,
                                 line: machine.name + " · " + machine.line, action: .init(step: .manage, label: CoreCopy.serviceManage))
        }
        return FfiConnection(id: id, name: name, state: .off,
                             line: helper.view.notRevoked ? CoreCopy.helperNotRevoked : CoreCopy.helperAbout,
                             action: .init(step: .connect, label: CoreCopy.helperConnect))
    }

    private func source(_ id: String, _ kind: AgendaKind, _ access: AgendaAccess?) -> FfiConnection {
        let setting = "helper." + id
        let state: FfiConnectionState
        let action: FfiConnectionAction?
        switch access {
        case nil:
            state = .off
            action = .init(step: .connect, label: CoreCopy.serviceConnect)
        case .asking:
            state = .connecting
            action = nil
        case .unasked:
            state = .needsYou
            action = .init(step: .allow, label: CoreCopy.agendaAllow)
        case .refused, .limited:
            state = .needsYou
            action = .init(step: .systemSettings, label: CoreCopy.agendaSystemSettings)
        case .granted:
            state = .on
            action = .init(step: .disconnect, label: CoreCopy.serviceDisconnect)
        }
        return FfiConnection(id: id, name: SettingMeta.label(setting), state: state,
                             line: kind.trouble(access) ?? SettingMeta.help(setting), action: action)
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
                // The brief says it too.
                SettingToggle("helper.today", plain: true, store.binding(\.helper.today)).disabled(helper.brief)
            }
            if helper.calendar || helper.reminders {
                Rule()
                SettingToggle("helper.brief", store.binding(\.helper.brief))
            }
        }
    }
}

private extension FfiConnection {
    var bundleId: String? { Buddy.Source.bundleId(id) }

    var settingId: String { id == "t3_code" ? "helper.servers" : "helper." + id }
}

struct ConnectionRow: View {
    let item: FfiConnection
    /// Of its button, where it is not the one of the connection.
    var id: String?
    let perform: () -> Void

    var body: some View {
        HStack(spacing: Space.gap) {
            AppIcon(bundleId: item.bundleId, symbol: Buddy.Source.symbol(item.id))
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(item.name).font(Type.label.weight(DesignTokens.TypeWeight.medium))
                HStack(alignment: .firstTextBaseline, spacing: Space.tight) {
                    if item.state == .connecting {
                        ProgressView().controlSize(.small)
                    } else if item.state == .needsYou {
                        Image(systemName: "exclamationmark.triangle").foregroundStyle(Onset.warning)
                    }
                    Text(verbatim: item.line).font(Type.body).muted().fixedSize(horizontal: false, vertical: true)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
            if let action = item.action {
                if action.step == .disconnect {
                    Menu {
                        Button(action.label, systemImage: "minus.circle", role: .destructive, action: perform)
                    } label: {
                        Label(CoreCopy.serviceConnected, systemImage: "checkmark")
                    }.menuStyle(.button).menuIndicator(.hidden).buttonStyle(.other).fixedSize()
                        .accessibilityIdentifier(id ?? item.settingId)
                        .accessibilityLabel("\(CoreCopy.serviceConnected) \(item.name)")
                } else {
                    Button(action.label, action: perform).fixedSize()
                        .accessibilityIdentifier(id ?? item.settingId)
                        .accessibilityLabel("\(action.label) \(item.name)")
                }
            }
        }.padding(.horizontal, Space.row).padding(.vertical, Space.inset)
            .frame(minHeight: LayoutSize.settingRowHelp)
    }
}

extension AgendaKind {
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
    @State private var connecting: ProviderPreset?
    @State private var clearing = false
    /// Of the services that are connected, the one the user picked instead of the suggested one. It answers nothing yet.
    @State var picked: ProviderId?

    var body: some View {
        Card {
            SettingToggle("helper.talk", store.binding(\.helper.talk))
            Rule()
            // Also while it is off, so that keys another shortcut has can be changed first.
            ShortcutRow(use: .talk)
            Rule()
            answers
            Rule()
            SettingToggle("helper.read_window", store.binding(\.helper.readWindow)).disabled(!store.settings.helper.talk || store.settings.helper.answers == nil)
            Rule()
            SettingToggle("helper.keep_talks", store.binding(\.helper.keepTalks)).disabled(!store.settings.helper.talk && !store.settings.helper.keepTalks)
            if store.helper.hasTalks {
                Rule()
                SettingRow("Saved conversations", help: "Turning this off keeps what is saved already.") {
                    HStack(spacing: Space.small) {
                        Button("Show in Finder") { store.askHelper(.showTalks) }.buttonStyle(.other)
                        Button("Delete…") { clearing = true }.buttonStyle(.quiet)
                    }
                }
            }
        }
        .confirmationDialog("Delete all saved conversations with Buddy?", isPresented: $clearing) {
            Button("Delete conversations", systemImage: "trash", role: .destructive) { store.askHelper(.clearTalks) }
        }
        .task { if store.settings.providers.contains(where: { $0.id == .chatgpt }) { await store.readChatgpt() } }
        .sheet(item: $connecting) { service in
            if service.id == .chatgpt { ChatGptSheet(answers: true) }
            else { ServiceSheet(preset: service, saved: store.service(service), answers: true) }
        }
    }

    @ViewBuilder private var answers: some View {
        let id = "helper.answers"
        let services = store.settings.providers.filter(\.isAService)
        let chosen = store.settings.answersWith
        // The words say what a service gets before the click that chooses it.
        let named = chosen ?? services.first { $0.id == picked } ?? store.settings.suggestedAnswers
        let consent = named.map { answersConsent(service: $0.record, search: store.settings.helper.webSearch) + ($0.id == .chatgpt ? " " + CoreCopy.chatgptPlanLimits : "") }
        SettingRow(named.map { answersWith(service: $0.name) } ?? SettingMeta.label(id),
                   help: consent ?? (services.isEmpty ? CoreCopy.answersAbout : SettingMeta.help(id))) {
            let talk = store.settings.helper.talk
            if chosen == nil {
                HStack(spacing: Space.small) {
                    others(than: named?.id ?? .chatgpt, services)
                    Button(named.map { answersUse(service: $0.name) } ?? CoreCopy.answersConnect) { use(named?.id ?? .chatgpt) }
                        .buttonStyle(talk ? .main : .other).accessibilityIdentifier(id)
                }.disabled(!talk)
            } else if services.count == 1, let only = named {
                Toggle(answersWith(service: only.name), isOn: Binding(
                    get: { chosen != nil }, set: { on in store.update { $0.helper.answers = on ? only.id : nil } }))
                    .disabled(!talk).accessibilityIdentifier(id)
            } else {
                MenuButton(SettingMeta.label(id), value: chosen?.name ?? CoreCopy.fixSlipsOff) {
                    Picker(SettingMeta.label(id), selection: store.binding(\.helper.answers)) {
                        Text(CoreCopy.fixSlipsOff).tag(ProviderId?.none)
                        ForEach(services) { Text($0.name).tag(Optional($0.id)) }
                    }.pickerStyle(.inline)
                }.disabled(!talk).accessibilityIdentifier(id)
            }
        }
    }

    /// Every other service. One that is connected takes the place of the suggested one, so that the words beside the button
    /// are about it. The rest are connected first, in a sheet with the same words.
    private func others(than first: ProviderId, _ connected: [ProviderConfig]) -> some View {
        MenuButton(CoreCopy.answersOther, value: CoreCopy.answersOther) {
            ForEach(connected.filter { $0.id != first }) { service in
                Button(service.name) { picked = service.id }
            }
            Divider()
            ForEach(ProviderPreset.answering.filter { preset in preset.id != first && !connected.contains { $0.id == preset.id } }) { preset in
                Button("\(preset.rawValue)…") { connecting = preset }
            }
        }
    }

    /// Chooses a service, or opens its sheet when something is missing there.
    private func use(_ id: ProviderId) {
        let ready = store.settings.providers.contains { $0.id == id } && (id != .chatgpt || store.chatgpt?.signIn == nil)
        if ready { store.update { $0.helper.answers = id } }
        else { connecting = ProviderPreset.answering.first { $0.id == id } }
    }
}

/// In the sheet of a service that was opened to let it answer: what it gets, and once it is connected
/// how to ask.
struct AnswersIntro: View {
    @Environment(Store.self) private var store
    let service: ProviderConfig
    var connected = false

    var body: some View {
        if connected {
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(CoreCopy.answersOn).font(Type.label)
                Text(askHint(shortcut: store.settings.helper.talkShortcut.display) + ".").muted()
            }
        } else {
            Text(answersWith(service: service.name)).font(Type.label)
            Text(answersConsent(service: service.record, search: store.settings.helper.webSearch)).muted().fixedSize(horizontal: false, vertical: true)
        }
    }
}

extension Settings {
    /// The connected service that answers questions.
    var answersWith: ProviderConfig? { providers.first { $0.id == helper.answers && $0.isAService } }
    var suggestedAnswers: ProviderConfig? {
        let id = InflectCore.suggestedAnswers(settings: record)
        return providers.first { $0.id.value == id }
    }
}

/// Alerts are available once a machine or an agent is connected. The switches are for all of them.
struct HelperGroup: View {
    @Environment(Store.self) private var store

    var body: some View {
        CardGroup(CoreCopy.helperAlerts, about: CoreCopy.helperAlertsAbout) {
            SettingToggle("helper.waiting", store.binding(\.helper.waiting))
            Rule()
            SettingToggle("helper.finished", plain: true, store.binding(\.helper.finished))
            Rule()
            SettingToggle("helper.failed", plain: true, store.binding(\.helper.failed))
            // Only threads of T3 Code are read and written to.
            if !store.helper.view.machines.isEmpty {
                Rule()
                ThreadSettings()
            }
        }
    }
}

struct MachineSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var connecting = false
    @Environment(Store.self) private var store
    @State private var again: HelperMachine?
    @State private var leaving: HelperMachine?

    var body: some View {
        let machines = store.helper.view.machines
        SheetPage(SettingMeta.groupLabel("helper.waiting")) {
            if !machines.isEmpty {
                ScrollView {
                    Card {
                        ForEach(machines, id: \.server) { machine in
                            if machine.server != machines.first?.server { Rule() }
                            row(machine)
                        }
                    }
                }.scrollerInMargin(Space.menu).frame(maxHeight: LayoutSize.sheetList)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if store.helper.view.notRevoked { Text(CoreCopy.helperNotRevoked).muted() }
        } buttons: {
            Button(CoreCopy.helperConnectAnother, systemImage: "plus") { connecting = true }
            Spacer()
            Button("Done") { dismiss() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
        }
        .sheet(isPresented: $connecting) { HelperSheet() }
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
    private static let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.t3tools.t3code")
    /// While the MCP URL is asked for, which T3 Code shows.
    private var offersApp: Bool {
        switch store.helper.view.attempt {
        case .refused, nil: true
        default: false
        }
    }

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
            if attempt == .inBrowser {
                Button(CoreCopy.browserAgain) { store.askHelper(.stopConnecting); connect() }.buttonStyle(.quiet).padding(.leading, -Space.gap)
            } else if offersApp, let app = Self.app {
                Button(CoreCopy.helperOpenApp) { NSWorkspace.shared.open(app) }.buttonStyle(.quiet).padding(.leading, -Space.gap)
            }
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
