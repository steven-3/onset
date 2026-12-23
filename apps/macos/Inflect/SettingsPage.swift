import InflectCore
import SwiftUI

private enum SettingMeta {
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

private enum ModelMemory: String, CaseIterable {
    case keep = "Keep loaded", unload = "Unload when idle"
}

struct SettingsPage: View {
    @Environment(Store.self) private var store
    @State private var recording = false
    @State private var license = false
    private var repository: URL? { Links.repository }
    var body: some View {
        @Bindable var store = store
        VStack(alignment: .leading, spacing: 0) {
            PageHeader("Settings") {
                Segments(items: SettingsTab.allCases, selection: $store.tab, label: "Settings")
            }
            ScrollViewReader { reader in
                ScrollView {
                    VStack(alignment: .leading, spacing: Space.section) {
                        switch store.tab {
                        case .general: general
                        case .privacy: privacy
                        case .about: about
                        }
                    }.padding(.top, Space.inset).padding(.bottom, Space.section).id(Self.page)
                }.scrollerInMargin()
                    .task(id: store.showUpdates) {
                        guard store.showUpdates, store.tab == .general else { return }
                        // The updates are the last group. The rows have no place yet when the page has only just appeared.
                        for wait in [50, 250] {
                            try? await Task.sleep(for: .milliseconds(wait))
                            reader.scrollTo(Self.page, anchor: .bottom)
                        }
                        store.showUpdates = false
                    }
            }.id(store.tab).transition(.opacity)
        }.motion(store.tab)
        .sheet(isPresented: $recording) { ShortcutRecorder() }
        .sheet(isPresented: $license) {
            LicenseView { license = false }
        }
    }

    private static let page = "page"

    /// A row with the words of a setting from the Rust schema. `plain` when its label says enough.
    private func setting(_ id: String, plain: Bool = false, help: String? = nil,
                         @ViewBuilder control: @escaping () -> some View) -> some View {
        SettingRow(SettingMeta.label(id), help: plain ? nil : help ?? SettingMeta.help(id), control: control)
    }

    private func toggle(_ id: String, plain: Bool = false, help: String? = nil, _ value: Binding<Bool>) -> some View {
        setting(id, plain: plain, help: help) { Toggle(SettingMeta.label(id), isOn: value).accessibilityIdentifier(id) }
    }

    @ViewBuilder private var general: some View {
        CardGroup(SettingMeta.groupLabel("hotkey")) {
            setting("hotkey", help: store.settings.paste.pasteAtCursor ? nil : "Release to copy text. Esc cancels.") {
                Keycap(text: store.settings.hotkey.display)
                Button("Record shortcut") { recording = true }.accessibilityIdentifier("hotkey")
            }
            Rule()
            toggle("activation", store.handsFree)
            Rule()
            toggle("smart_formatting", store.binding(\.smartFormatting))
            Rule()
            toggle("live_words", store.binding(\.liveWords))
            Rule()
            setting("mic_device", plain: true) {
                if store.microphones.isEmpty {
                    Text("No microphone available").muted().accessibilityIdentifier("mic_device")
                } else {
                    if case .recording = store.status { MicMeter() }
                    MenuButton(SettingMeta.label("mic_device"), value: store.currentMic) {
                        Picker(SettingMeta.label("mic_device"), selection: store.binding(\.micDevice)) {
                            Text(store.microphones.first { $0.isDefault }?.name ?? "Default").tag(String?.none)
                            ForEach(store.microphones.filter { !$0.isDefault }, id: \.id) { mic in Text(mic.name).tag(Optional(mic.id)) }
                        }.pickerStyle(.inline)
                    }.accessibilityIdentifier("mic_device")
                }
            }
        }
        appStyles
        CardGroup(SettingMeta.groupLabel("paste.paste_at_cursor")) {
            setting("paste.paste_at_cursor", plain: true) {
                Segments(items: DeliveryChoice.allCases, selection: store.deliveryChoice, label: SettingMeta.label("paste.paste_at_cursor"))
                    .accessibilityIdentifier("paste.paste_at_cursor")
            }
            Rule()
            toggle("paste.restore_clipboard", plain: true, store.binding(\.paste.restoreClipboard))
                .disabled(!store.settings.paste.pasteAtCursor)
        }
        CardGroup(SettingMeta.groupLabel("launch_at_login")) {
            toggle("launch_at_login", plain: true, Binding(get: { store.settings.launchAtLogin },
                                                           set: { value in Task { await store.login(value) } }))
            Rule()
            toggle("sounds", plain: true, store.binding(\.sounds))
        }
        updates
    }

    private var updates: some View {
        CardGroup(SettingMeta.groupLabel("updates.channel")) {
            SettingRow("Version", help: store.buildInfo.summary) {
                Text(store.buildInfo.channelLabel).pill()
            }
            Rule()
            setting("updates.channel") {
                Segments(items: UpdateChannelChoice.allCases, selection: store.updateChannelChoice,
                         label: SettingMeta.label("updates.channel"))
                    .accessibilityIdentifier("updates.channel")
            }
            Rule()
            toggle("updates.auto_check",
                   help: store.buildInfo.isDev ? "Development builds only check when you choose Check now." : nil,
                   store.binding(\.updates.autoCheck))
            Rule()
            SettingRow(CoreCopy.updateCheck, help: store.updateState.line) { UpdateActions(offersCheck: true) }
        }
    }

    private var appStyles: some View {
        CardGroup(SettingMeta.groupLabel("app_styles.enabled")) {
            toggle("app_styles.enabled", store.binding(\.appStyles.enabled))
            if store.settings.appStyles.enabled {
                let rules = store.settings.appStyles.rules
                ForEach(rules.filter { !$0.builtIn } + rules.filter(\.builtIn), id: \.id) { rule in
                    Rule()
                    SettingRow(rule.name, help: rule.examples) {
                        if !rule.builtIn {
                            Button("Remove \(rule.name)", systemImage: "minus.circle") { store.removeRule(rule.id) }
                                .buttonStyle(.icon)
                        }
                        MenuButton("Style for \(rule.name)", value: store.ruleStyle(rule).wrappedValue.name) {
                            Picker("Style for \(rule.name)", selection: store.ruleStyle(rule)) {
                                ForEach(Style.allCases, id: \.self) { Text($0.name).tag($0) }
                            }.pickerStyle(.inline)
                        }.fixedSize().disabled(!rule.enabled)
                        Toggle("Use a style for \(rule.name)", isOn: store.ruleEnabled(rule))
                            .help(rule.enabled ? "Turn off this rule" : "Turn on this rule")
                    }
                }
                Rule()
                SettingRow("Add an app", help: "Choose an open app to give it its own style.") {
                    MenuButton("Add an app", value: "Choose app") {
                        let candidates = StyleCandidate.running(excluding: rules)
                        if candidates.isEmpty { Text("No other open apps") }
                        ForEach(candidates) { app in Button(app.name) { store.addRule(for: app) } }
                    }
                }
            }
        }
    }

    @ViewBuilder private var privacy: some View {
        CardGroup("Permissions") {
            ForEach(store.engine.isDemo ? [.microphone, .accessibility] : PermissionKind.allCases, id: \.self) { kind in
                if kind != .microphone { Rule() }
                SettingRow(kind.rawValue, help: kind == .microphone ? "Lets Onset hear you while you dictate." :
                        kind == .accessibility ? "Lets Onset insert text into the active app." : "Allows shortcuts without Accessibility.") {
                    if store.permissions[kind] == .granted {
                        Label("Allowed", systemImage: "checkmark").foregroundStyle(Onset.secondary)
                    } else {
                        Button(store.permissionAction(kind)) { Task { await store.request(kind) } }
                            .accessibilityLabel(store.permissionAction(kind, includeName: true))
                    }
                }
            }
        }
        CardGroup(SettingMeta.groupLabel("history.retention_days")) {
            setting("history.retention_days") {
                MenuButton("History retention", value: Self.retention(kept)) {
                    Picker("History retention", selection: Binding(
                        get: { kept },
                        set: { days in store.update {
                            $0.history.enabled = days != .max
                            $0.history.retentionDays = days == 0 || days == .max ? nil : days
                        }}
                    )) {
                        ForEach([UInt32.max, 1, 7, 30, 90, 0], id: \.self) { Text(Self.retention($0)).tag($0) }
                    }.pickerStyle(.inline)
                }.accessibilityIdentifier("history.retention_days")
            }.accessibilityElement(children: .contain).accessibilityIdentifier("history.enabled")
        }
        CardGroup(SettingMeta.groupLabel("warm.unload_after_idle_secs")) {
            SettingRow("Speech model") {
                Segments(items: ModelMemory.allCases, selection: Binding(
                    get: { store.settings.warm.unloadAfterIdleSecs == nil ? .keep : .unload },
                    set: { value in store.update { $0.warm.unloadAfterIdleSecs = value == .unload ? 300 : nil } }
                ), label: "Speech model memory")
            }
            if let seconds = store.settings.warm.unloadAfterIdleSecs {
                Rule()
                setting("warm.unload_after_idle_secs") {
                    MenuButton(SettingMeta.label("warm.unload_after_idle_secs"), value: Self.minutes(seconds / 60)) {
                        Picker(SettingMeta.label("warm.unload_after_idle_secs"), selection: store.binding(\.warm.unloadAfterIdleSecs)) {
                            ForEach([UInt32(1), 5, 10, 30], id: \.self) { Text(Self.minutes($0)).tag(Optional($0 * 60)) }
                        }.pickerStyle(.inline)
                    }.accessibilityIdentifier("warm.unload_after_idle_secs")
                }
            }
        }
        HStack {
            Label("Audio never leaves this Mac.", systemImage: "lock").muted()
            Spacer()
            MenuButton("Open System Settings", value: "Open System Settings") {
                ForEach(PermissionKind.allCases, id: \.self) { kind in
                    Button(kind.rawValue) { store.perform { try $0.openSettings(kind) } }
                }
            }
        }
    }

    /// Days a dictation is kept: none, a number, or for ever as 0.
    private var kept: UInt32 {
        store.settings.history.enabled ? store.settings.history.retentionDays ?? 0 : .max
    }
    private static func retention(_ days: UInt32) -> String {
        switch days {
        case .max: "Don’t save"
        case 0: "Forever"
        case 1: "1 day"
        default: "\(days) days"
        }
    }
    private static func minutes(_ count: UInt32) -> String { count == 1 ? "1 minute" : "\(count) minutes" }

    @ViewBuilder private var about: some View {
        Card {
            HStack(spacing: Space.row) {
                Brand(size: Space.block)
                VStack(alignment: .leading, spacing: Space.unit) {
                    Text("Onset").font(Type.section)
                    Text("Free, open-source dictation for Mac. No account or subscription required.").muted()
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

    var body: some View {
        HStack(spacing: Space.small) {
            switch store.updateState {
            case .ready, .waitingToInstall:
                Button(CoreCopy.updateRestart) { store.restartToUpdate() }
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
        SheetPage("Open-source licenses", width: EditorSize.sheet) {
            ScrollView {
                if let file = Bundle.main.url(forResource: "LICENSE", withExtension: nil),
                   let text = try? String(contentsOf: file, encoding: .utf8) {
                    Text(text.components(separatedBy: "\n\n").map { $0.replacingOccurrences(of: "\n", with: " ") }
                        .joined(separator: "\n\n")).textSelection(.enabled)
                } else {
                    Text("The license file is unavailable in this build.").muted()
                }
            }.scrollerInMargin(Space.menu).frame(height: EditorSize.licenseHeight)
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
    var body: some View {
        SheetPage("Record a shortcut", width: EditorSize.shortcut) {
            Text("Press the keys you want to hold while dictating. You’ll use the same shortcut twice for hands-free recording.")
                .muted().fixedSize(horizontal: false, vertical: true)
            Label(shortcut?.display ?? (invalid ? "Try Right Option or Control and Space" : "Press a shortcut…"),
                  systemImage: "keyboard").font(Type.label)
                .frame(maxWidth: .infinity, minHeight: EditorSize.shortcutBox)
                .modifier(FieldOutline()).environment(\.previewInteraction, .focus)
            HStack {
                Text("Current shortcut")
                Keycap(text: store.settings.hotkey.display)
                Spacer()
                Text("Esc to cancel").muted()
            }
        } buttons: {
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button("Save shortcut") {
                if let shortcut {
                    store.update { $0.hotkey = shortcut }
                    if store.error == nil { store.showHint(); dismiss() }
                }
            }.keyboardShortcut(.defaultAction).buttonStyle(.main).disabled(shortcut == nil)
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
                shortcut = Shortcut.parse(key: event.charactersIgnoringModifiers ?? "", flags: event.modifierFlags)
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
