import InflectCore
import SwiftUI

enum SettingMeta {
    static let all: [FfiSettingDescriptor] = settingDescriptors()
    static let byId: [String: FfiSettingDescriptor] = Dictionary(uniqueKeysWithValues: all.map { ($0.id, $0) })

    static func descriptor(_ id: String) -> FfiSettingDescriptor {
        guard let desc = byId[id] else { preconditionFailure("Missing setting descriptor \(id)") }
        return desc
    }

    static func label(_ id: String) -> String { descriptor(id).label }
    static func help(_ id: String) -> String { descriptor(id).help }
    static func groupLabel(_ id: String) -> String { descriptor(id).groupLabel }
}

struct MicMeter: View {
    @Environment(Store.self) private var store
    var body: some View {
        ProgressView(value: min(1, sqrt(max(0, store.level))))
            .progressViewStyle(OnsetProgress()).frame(width: Space.block)
            .accessibilityHidden(true)
    }
}

enum DeliveryChoice: String, CaseIterable {
    case cursor = "Paste at cursor", clipboard = "Clipboard only"
}

enum UpdateChannelChoice: String, CaseIterable {
    case stable = "Stable", nightly = "Nightly"

    init(_ channel: UpdateChannel) {
        self = channel == .nightly ? .nightly : .stable
    }

    var channel: UpdateChannel {
        self == .nightly ? .nightly : .stable
    }
}

extension Store {
    var deliveryChoice: Binding<DeliveryChoice> {
        Binding(get: { self.settings.paste.pasteAtCursor ? .cursor : .clipboard },
                set: { choice in
                    self.update { $0.paste.pasteAtCursor = choice == .cursor }
                    self.refreshPermissions()
                })
    }

    var updateChannelChoice: Binding<UpdateChannelChoice> {
        Binding(get: { UpdateChannelChoice(self.settings.updates.channel) },
                set: { choice in
                    self.update { $0.updates.channel = choice.channel }
                })
    }
}

/// A row with the words of a setting from the Rust schema. `plain` when its label says enough.
struct SettingItem<Control: View>: View {
    let id: String
    let plain: Bool
    let help: String?
    @ViewBuilder let control: () -> Control

    init(_ id: String, plain: Bool = false, help: String? = nil, @ViewBuilder control: @escaping () -> Control) {
        self.id = id
        self.plain = plain
        self.help = help
        self.control = control
    }

    var body: some View {
        SettingRow(SettingMeta.label(id), help: plain ? nil : help ?? SettingMeta.help(id), control: control)
    }
}

struct SettingToggle: View {
    let id: String
    let plain: Bool
    let help: String?
    @Binding var value: Bool

    init(_ id: String, plain: Bool = false, help: String? = nil, _ value: Binding<Bool>) {
        self.id = id
        self.plain = plain
        self.help = help
        _value = value
    }

    var body: some View {
        SettingItem(id, plain: plain, help: help) {
            Toggle(SettingMeta.label(id), isOn: $value).accessibilityIdentifier(id)
        }
    }
}

/// The shortcuts the user can record.
enum ShortcutUse {
    case holdToTalk, pasteLast, talk

    var id: String {
        switch self {
        case .holdToTalk: "hotkey"
        case .pasteLast: "paste_last.shortcut"
        case .talk: "helper.talk_shortcut"
        }
    }
    var path: WritableKeyPath<Settings, HotkeyBinding> {
        switch self {
        case .holdToTalk: \.hotkey
        case .pasteLast: \.pasteLast.shortcut
        case .talk: \.helper.talkShortcut
        }
    }
    var about: String {
        switch self {
        case .holdToTalk: "Press the keys you want to hold while dictating. You’ll use the same shortcut twice for hands-free recording."
        case .pasteLast: CoreCopy.pasteLastRecord
        case .talk: CoreCopy.talkRecord
        }
    }
    var example: String {
        switch self {
        case .holdToTalk: "Try Right Option or Control and Space"
        case .pasteLast: "Try Control, Command and V"
        case .talk: "Try Right Command or Control and Space"
        }
    }
}

/// A shortcut, on the button that records another one.
struct ShortcutRow: View {
    @Environment(Store.self) private var store
    @State private var recording = false
    var use = ShortcutUse.holdToTalk
    var help: String?

    var body: some View {
        let shortcut = store.settings[keyPath: use.path].display
        SettingItem(use.id, help: help) {
            Button { recording = true } label: {
                HStack(spacing: Space.small) {
                    Text(shortcut)
                    Image(systemName: "pencil").muted()
                }
            }.accessibilityLabel("Record shortcut").accessibilityValue(shortcut)
                .accessibilityIdentifier(use.id).help("Record shortcut")
        }.sheet(isPresented: $recording) { ShortcutRecorder(use: use) }
    }
}

/// The language the user speaks, of those the speech model knows.
struct LanguageRow: View {
    @Environment(Store.self) private var store

    var body: some View {
        let id = "spoken_language"
        let menu = languageMenu(choice: store.settings.spokenLanguage, modelLanguages: store.activeModel?.languages ?? [])
        let name = menu.choices.first { $0.id == menu.current }?.label ?? menu.current
        SettingItem(id, help: menu.note) {
            if menu.note != nil {
                Text(name).muted().accessibilityIdentifier(id)
            } else {
                MenuButton(SettingMeta.label(id), value: name) {
                    Picker(SettingMeta.label(id), selection: Binding(
                        get: { menu.current },
                        set: { chosen in store.update { $0.spokenLanguage = chosen } }
                    )) {
                        ForEach(menu.choices, id: \.id) { Text($0.label).tag($0.id) }
                    }.pickerStyle(.inline)
                }.accessibilityIdentifier(id)
            }
        }
    }
}

/// Leaves out what others say. The model it needs comes when it is turned on, and shows here how far
/// it is.
struct OwnVoiceRow: View {
    @Environment(Store.self) private var store

    var body: some View {
        let id = "own_voice"
        let about = ownVoiceAbout(on: store.settings.ownVoice, model: store.activeModel?.record,
                                  installed: store.installed.map(\.spec.id.value))
        let model = store.catalog.first { $0.id.value == about.modelId }
        let missing = about.available && store.settings.ownVoice && !store.installed.contains { $0.spec.id.value == about.modelId }
        VStack(alignment: .leading, spacing: 0) {
            SettingItem(id, help: about.help) {
                HStack(spacing: Space.small) {
                    if missing, let model { ModelDownloadButton(model: model) }
                    Toggle(SettingMeta.label(id), isOn: about.available ? store.binding(\.ownVoice) : .constant(false))
                        .disabled(!about.available).accessibilityIdentifier(id)
                }.fixedSize()
            }
            if missing, let model, store.progress[model.id] != nil {
                ModelDownloadStatus(model: model).padding([.horizontal, .bottom], Space.row)
            }
        }
    }
}

/// The same choice as the switch in a service sheet.
struct FixSlipsRow: View {
    @Environment(Store.self) private var store
    @State private var connecting = false

    var body: some View {
        let id = "fix_slips"
        let services = store.settings.providers.filter(\.isAService)
        let chosen = services.first { $0.id == store.settings.fixSlips }
        let hasPlan = services.contains { $0.id == .chatgpt }
        let help = hasPlan ? "\(SettingMeta.help(id)) \(CoreCopy.chatgptPlanLimits)" : SettingMeta.help(id)
        SettingItem(id, help: services.isEmpty ? CoreCopy.chatgptAbout : help) {
            if services.isEmpty {
                Button(CoreCopy.fixSlipsConnect) { connecting = true }.accessibilityIdentifier(id)
            } else {
                MenuButton(SettingMeta.label(id), value: chosen?.name ?? CoreCopy.fixSlipsOff) {
                    Picker(SettingMeta.label(id), selection: store.binding(\.fixSlips)) {
                        Text(CoreCopy.fixSlipsOff).tag(ProviderId?.none)
                        ForEach(services) { Text($0.name).tag(Optional($0.id)) }
                    }.pickerStyle(.inline)
                    if !hasPlan {
                        Divider()
                        Button(CoreCopy.fixSlipsConnect) { connecting = true }
                    }
                }.accessibilityIdentifier(id)
            }
        }
        .sheet(isPresented: $connecting) { ChatGptSheet() }
    }
}

struct SettingsPage: View {
    @Environment(Store.self) private var store
    @State private var license = false
    @State private var hover: PermissionKind?
    private var repository: URL? { Links.repository }
    var body: some View {
        @Bindable var store = store
        VStack(alignment: .leading, spacing: 0) {
            PageHeader("Settings") {
                Segments(items: SettingsTab.allCases, selection: $store.tab, label: "Settings")
            }
            ScrollView {
                VStack(alignment: .leading, spacing: Space.section) {
                    switch store.tab {
                    case .general: general
                    case .helper:
                        TalkGroup()
                        AgendaGroup()
                        HelperGroup()
                    case .privacy: privacy
                    case .about: about
                    }
                }.padding(.top, Space.inset).padding(.bottom, Space.section)
            }.scrollerInMargin().id(store.tab).transition(.opacity)
        }.motion(store.tab)
        .sheet(isPresented: $license) { LicenseView { license = false } }
    }

    @ViewBuilder private var general: some View {
        CardGroup(SettingMeta.groupLabel("hotkey")) {
            ShortcutRow(help: store.settings.paste.pasteAtCursor ? nil : "Release to copy text. Esc cancels.")
            Rule()
            SettingToggle("activation", store.handsFree)
            Rule()
            SettingItem("mic_device", plain: true) {
                if store.microphones.isEmpty {
                    Text("No microphone available").muted().accessibilityIdentifier("mic_device")
                } else {
                    if case .recording = store.status { MicMeter() }
                    MenuButton(SettingMeta.label("mic_device"), value: store.currentMic) {
                        Picker(SettingMeta.label("mic_device"), selection: store.binding(\.micDevice)) {
                            Text(store.microphones.first { $0.isDefault }?.name ?? "Default").tag(String?.none)
                            ForEach(store.microphones.filter { !$0.isDefault || $0.id == store.settings.micDevice }, id: \.id) { mic in Text(mic.name).tag(Optional(mic.id)) }
                            if let chosen = store.settings.micDevice, !store.microphones.contains(where: { $0.id == chosen }) {
                                Text(CoreCopy.micNotConnected).tag(Optional(chosen))
                            }
                        }.pickerStyle(.inline)
                    }.accessibilityIdentifier("mic_device")
                }
            }
            Rule()
            LanguageRow()
            Rule()
            SettingToggle("live_words", store.binding(\.liveWords))
            Rule()
            OwnVoiceRow()
        }
        CardGroup("Formatting and corrections") {
            SettingToggle("smart_formatting", store.binding(\.smartFormatting))
            Rule()
            FixSlipsRow()
            Rule()
            SettingToggle("read_screen", store.binding(\.readScreen))
            Rule()
            SettingToggle("learn_from_edits", help: store.settings.history.enabled ? nil : CoreCopy.learnNeedsHistory,
                          store.binding(\.learnFromEdits))
                .disabled(!store.settings.history.enabled || !store.settings.paste.pasteAtCursor)
        }
        CardGroup(SettingMeta.groupLabel("paste.paste_at_cursor")) {
            SettingItem("paste.paste_at_cursor", plain: true) {
                Segments(items: DeliveryChoice.allCases, selection: store.deliveryChoice, label: SettingMeta.label("paste.paste_at_cursor"))
                    .accessibilityIdentifier("paste.paste_at_cursor")
            }
            Rule()
            SettingToggle("paste.restore_clipboard", plain: true, store.binding(\.paste.restoreClipboard))
                .disabled(!store.settings.paste.pasteAtCursor)
            Rule()
            SettingToggle("paste_last.enabled", store.binding(\.pasteLast.enabled))
            Rule()
            ShortcutRow(use: .pasteLast).disabled(!store.settings.pasteLast.enabled)
        }
        CardGroup(SettingMeta.groupLabel("launch_at_login")) {
            SettingToggle("launch_at_login", plain: true, Binding(get: { store.settings.launchAtLogin },
                                                                  set: { value in Task { await store.login(value) } }))
            Rule()
            SettingToggle("sounds", plain: true, store.binding(\.sounds))
        }
        memory
        updates
    }

    private var memory: some View {
        let id = "warm.unload_after_idle_secs"
        return CardGroup(SettingMeta.groupLabel(id)) {
            SettingItem(id) {
                MenuButton(SettingMeta.label(id), value: Self.idle(store.settings.warm.unloadAfterIdleSecs)) {
                    Picker(SettingMeta.label(id), selection: store.binding(\.warm.unloadAfterIdleSecs)) {
                        ForEach([automaticIdleSecs(), nil, 60, 300, 600, 1800] as [UInt32?], id: \.self) {
                            Text(Self.idle($0)).tag($0)
                        }
                    }.pickerStyle(.inline)
                }.accessibilityIdentifier("warm.unload_after_idle_secs")
            }
        }
    }

    private var updates: some View {
        CardGroup(SettingMeta.groupLabel("updates.channel")) {
            SettingRow("Version \(store.buildInfo.summary)", help: store.updateState.line) { UpdateActions(offersCheck: true) }
            Rule()
            SettingItem("updates.channel") {
                Segments(items: UpdateChannelChoice.allCases, selection: store.updateChannelChoice,
                         label: SettingMeta.label("updates.channel"))
                    .accessibilityIdentifier("updates.channel")
            }
            Rule()
            SettingToggle("updates.auto_check",
                          help: store.buildInfo.isDev ? "Development builds only check when you choose Check now." : nil,
                          store.binding(\.updates.autoCheck))
        }
    }

    @ViewBuilder private var privacy: some View {
        CardGroup("Permissions") {
            ForEach(store.engine.isDemo ? [.microphone, .accessibility] : PermissionKind.allCases, id: \.self) { kind in
                if kind != .microphone { Rule() }
                SettingRow(kind.rawValue, help: kind == .microphone ? "Records while you dictate." :
                        kind == .accessibility ? "Inserts text and learns how you spell names." : "Allows shortcuts without Accessibility.") {
                    if store.permissions[kind] == .granted {
                        let open = "Open \(kind.rawValue) in System Settings"
                        Button(open, systemImage: "arrow.up.forward.square") { store.perform { try $0.openSettings(kind) } }
                            .buttonStyle(.icon).help(open).revealed(hover == kind)
                        Label("Allowed", systemImage: "checkmark").foregroundStyle(Onset.secondary)
                    } else {
                        Button(store.permissionAction(kind)) { Task { await store.request(kind) } }
                            .accessibilityLabel(store.permissionAction(kind, includeName: true))
                    }
                }.contentShape(Rectangle())
                    .onHover { inside in
                        if inside { hover = kind } else if hover == kind { hover = nil }
                    }
            }
        }
        CardGroup(SettingMeta.groupLabel("history.retention_days")) {
            SettingItem("history.retention_days") {
                MenuButton("History retention", value: Self.retention(kept)) {
                    Picker("History retention", selection: Binding(
                        get: { kept },
                        set: { days in store.update {
                            $0.history.enabled = days != .none
                            $0.history.retentionDays = if case .days(let days) = days { days } else { nil }
                        }}
                    )) {
                        ForEach(Self.choices.contains(kept) ? Self.choices : Self.choices + [kept], id: \.self) { Text(Self.retention($0)).tag($0) }
                    }.pickerStyle(.inline)
                }.accessibilityIdentifier("history.retention_days")
            }.accessibilityElement(children: .contain).accessibilityIdentifier("history.enabled")
        }
        Label("Audio never leaves this Mac.", systemImage: "lock").muted()
    }

    private enum Kept: Hashable { case none, days(UInt32), forever }
    private static let choices: [Kept] = [.none, .days(1), .days(7), .days(30), .days(90), .forever]
    private var kept: Kept {
        store.settings.history.enabled ? store.settings.history.retentionDays.map(Kept.days) ?? .forever : .none
    }
    private static func retention(_ kept: Kept) -> String {
        switch kept {
        case .none: "Don’t save"
        case .forever: "Forever"
        case .days(1): "1 day"
        case .days(let days): "\(days) days"
        }
    }
    /// How long idle models stay, in the words of the setting.
    private static func idle(_ seconds: UInt32?) -> String {
        guard case let .number(_, _, _, _, none, automatic) = SettingMeta.descriptor("warm.unload_after_idle_secs").kind
        else { return "" }
        guard let seconds else { return none ?? "" }
        if seconds == automaticIdleSecs(), let automatic { return automatic }
        return seconds < 120 ? "1 minute" : "\(seconds / 60) minutes"
    }

    @ViewBuilder private var about: some View {
        Card {
            HStack(spacing: Space.row) {
                Brand(size: Space.block)
                VStack(alignment: .leading, spacing: Space.unit) {
                    Text("Onset").font(Type.section)
                    Text(store.buildInfo.summary).muted()
                    Text("Open-source dictation for Mac. No account required.").muted()
                }
            }.cardRow()
        }
        CardGroup("Open source") {
            SettingRow("Source code") {
                Button("View on GitHub ↗") { if let repository { NSWorkspace.shared.open(repository) } }.disabled(repository == nil)
                    .help(repository == nil ? "The repository link is unavailable in this build." : "View source code")
            }
            Rule()
            SettingRow("Report an issue") {
                Button("Open issues ↗") { if let repository { NSWorkspace.shared.open(repository.appending(path: "issues")) } }
                    .disabled(repository == nil)
                    .help(repository == nil ? "The issues link is unavailable in this build." : "Open issues")
            }
            Rule()
            SettingRow("Open-source licenses") { Button("View licenses") { license = true } }
        }
        HStack {
            Label("Your audio stays on this Mac.", systemImage: "lock").muted()
            Spacer()
            Button("Privacy settings") { store.tab = .privacy }.buttonStyle(.textLink)
        }
    }
}

/// What can be done about the update now, the same in Settings and the menu bar popover.
struct UpdateActions: View {
    @Environment(Store.self) private var store
    var offersCheck = false
    var install = CoreCopy.updateRestart

    var body: some View {
        HStack(spacing: Space.small) {
            switch store.updateState {
            case .ready, .waitingToInstall:
                Button(install) { store.restartToUpdate() }
                    .buttonStyle(.main).disabled(store.updateState.busy)
            case .unsupportedSchema(_, let releases), .failed(_, let releases):
                Button(CoreCopy.updateOpenReleases + " ↗") {
                    if let url = URL(string: releases) { NSWorkspace.shared.open(url) }
                }.buttonStyle(.textLink)
                if offersCheck { check }
            default:
                if offersCheck { check.disabled(store.updateState.busy) }
            }
        }.fixedSize()
    }

    private var check: some View {
        Button("Check now") { store.checkForUpdates() }
    }
}

struct LicenseView: View {
    var close: () -> Void
    var body: some View {
        SheetPage("Open-source licenses") {
            ScrollView {
                if let file = Bundle.main.url(forResource: "LICENSE", withExtension: nil),
                   let text = try? String(contentsOf: file, encoding: .utf8) {
                    Text(text.components(separatedBy: "\n\n").map { $0.replacingOccurrences(of: "\n", with: " ") }
                        .joined(separator: "\n\n")).textSelection(.enabled)
                } else {
                    Text("The license file is unavailable in this build.").muted()
                }
            }.scrollerInMargin(Space.menu).frame(height: LayoutSize.sheetList)
        } buttons: {
            Spacer()
            Button("Done") { close() }.keyboardShortcut(.defaultAction)
        }
    }
}

extension Store {
    var handsFree: Binding<Bool> {
        Binding(get: { self.settings.activation == .holdAndDoubleTap },
                set: { value in self.update { $0.activation = value ? .holdAndDoubleTap : .hold } })
    }
}

struct ShortcutRecorder: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var shortcut: HotkeyBinding?
    @State private var pendingModifier: (UInt16, HotkeyBinding)?
    @State private var invalid = false
    @State private var monitor: Any?
    var use = ShortcutUse.holdToTalk

    /// Why the recorded keys cannot be used, as when the other shortcut has them.
    private var problem: String? {
        guard let shortcut else { return nil }
        var settings = store.settings
        settings[keyPath: use.path] = shortcut
        return shortcutProblem(settings: settings.record)
    }

    var body: some View {
        let problem = problem
        SheetPage("Record a shortcut") {
            Text(use.about)
                .muted().fixedSize(horizontal: false, vertical: true)
            Label(shortcut?.display ?? (invalid ? use.example : "Press a shortcut…"),
                  systemImage: "keyboard").font(Type.label)
                .frame(maxWidth: .infinity, minHeight: LayoutSize.settingRowHelp)
                .modifier(FieldOutline()).environment(\.previewInteraction, .focus)
            if let problem { Text(problem).foregroundStyle(Onset.warning).fixedSize(horizontal: false, vertical: true) }
            HStack {
                Text("Current shortcut")
                Keycap(text: store.settings[keyPath: use.path].display)
                Spacer()
                Text("Esc to cancel").muted()
            }
        } buttons: {
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button("Save shortcut") {
                if let shortcut {
                    if store.update({ $0[keyPath: use.path] = shortcut }) {
                        if use == .holdToTalk { store.showHint() }
                        dismiss()
                    }
                }
            }.keyboardShortcut(.defaultAction).buttonStyle(.main).disabled(shortcut == nil || problem != nil)
        }
        .onAppear {
            store.setRecordingShortcut(true)
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .flagsChanged]) { event in
                if event.type == .flagsChanged {
                    if let binding = Shortcut.modifier(event) {
                        pendingModifier = (event.keyCode, binding)
                    } else if let (code, binding) = pendingModifier, code == event.keyCode {
                        shortcut = binding
                        invalid = false
                        pendingModifier = nil
                    }
                    return event
                }
                pendingModifier = nil
                if [53, 36, 48, 76].contains(event.keyCode) { return event }
                if event.keyCode == 49 && event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty { return event }
                shortcut = Shortcut.parse(event.keyCode, flags: event.modifierFlags)
                invalid = shortcut == nil
                return nil
            }
        }
        .onDisappear {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            store.setRecordingShortcut(false)
        }
    }
}
