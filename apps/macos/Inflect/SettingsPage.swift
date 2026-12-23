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
    let compact: Bool
    @Environment(Store.self) private var store
    @State private var recording = false
    @State private var license = false
    private var repository: URL? { Links.repository }
    var body: some View {
        @Bindable var store = store
        VStack(alignment: .leading, spacing: 0) {
            PageHeader(title: "Settings") { EmptyView() }
            Segments(items: SettingsTab.allCases, selection: $store.tab, label: "Settings")
                .frame(width: WorkspaceSize.tabs).padding(.top, compact ? Space.unit : Space.menu)
            ScrollViewReader { reader in
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        switch store.tab {
                        case .general: general
                        case .privacy: privacy
                        case .about: about
                        }
                    }
                }.scrollerInMargin()
                    .task(id: store.showUpdates) {
                        guard store.showUpdates, store.tab == .general else { return }
                        // The rows have no place yet when the page has only just appeared.
                        for wait in [50, 250] {
                            try? await Task.sleep(for: .milliseconds(wait))
                            reader.scrollTo(Self.updateRow, anchor: .bottom)
                        }
                        store.showUpdates = false
                    }
            }.id(store.tab).transition(.opacity)
                .padding(.top, compact ? Space.unit : EditorSize.inset)
            if store.tab == .privacy { privacyFooter }
            else if store.tab == .about { aboutFooter }
            else { Spacer().frame(height: Space.row) }
        }.motion(store.tab)
        .sheet(isPresented: $recording) { ShortcutRecorder() }
        .sheet(isPresented: $license) {
            LicenseView { license = false }
        }
    }

    private static let updateRow = "update-row"

    private func row(_ name: String, _ detail: String? = nil, _ height: CGFloat = EditorSize.action,
                     @ViewBuilder control: () -> some View) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(name).font(.system(size: TypeSize.label, weight: detail == nil ? .regular : .medium))
                if let detail { Text(detail).muted().fixedSize(horizontal: false, vertical: true) }
            }
            Spacer()
            control().labelsHidden().toggleStyle(SwitchControl())
        }.frame(minHeight: compact ? (detail == nil ? Space.setup : EditorSize.device) : height)
    }

    @ViewBuilder private var general: some View {
        Text(SettingMeta.groupLabel("hotkey")).sectionTitle(compact ? LayoutSize.control : Space.setup)
        VStack(spacing: 0) {
            row(SettingMeta.label("hotkey"), store.settings.paste.pasteAtCursor ? SettingMeta.help("hotkey") :
                    "Release to copy text. Esc cancels.", EditorSize.detail) {
                Keycap(text: store.settings.hotkey.display)
                Button("Record shortcut") { recording = true }.buttonStyle(ActionButton())
                    .accessibilityIdentifier("hotkey")
            }
            Rule()
            row(SettingMeta.label("activation"), SettingMeta.help("activation"), EditorSize.detail) {
                Toggle(SettingMeta.label("activation"), isOn: store.handsFree)
                    .accessibilityIdentifier("activation")
            }
            Rule()
            row(SettingMeta.label("smart_formatting"), SettingMeta.help("smart_formatting"),
                EditorSize.detail) {
                Toggle(SettingMeta.label("smart_formatting"), isOn: store.binding(\.smartFormatting))
                    .accessibilityIdentifier("smart_formatting")
            }
            Rule()
            row(SettingMeta.label("live_words"), SettingMeta.help("live_words"), EditorSize.detail) {
                Toggle(SettingMeta.label("live_words"), isOn: store.binding(\.liveWords))
                    .accessibilityIdentifier("live_words")
            }
            Rule()
            row(SettingMeta.label("mic_device"), nil, EditorSize.device) {
                if store.microphones.isEmpty {
                    Text("No microphone available").muted().accessibilityIdentifier("mic_device")
                } else {
                    if case .recording = store.status { MicMeter() }
                    Menu {
                        Picker(SettingMeta.label("mic_device"), selection: store.binding(\.micDevice)) {
                            Text(store.microphones.first { $0.isDefault }?.name ?? "Default").tag(String?.none)
                            ForEach(store.microphones.filter { !$0.isDefault }, id: \.id) { mic in Text(mic.name).tag(Optional(mic.id)) }
                        }.pickerStyle(.inline)
                    } label: {
                        HStack {
                            Text(store.currentMic).oneLine(store.currentMic)
                            Image(systemName: "chevron.down").font(Type.small)
                        }.frame(maxWidth: WorkspaceSize.microphone, minHeight: LayoutSize.target, alignment: .trailing)
                    }.menuStyle(.button).buttonStyle(QuietButton()).menuIndicator(.hidden).toggleStyle(.automatic)
                        .accessibilityLabel(SettingMeta.label("mic_device")).accessibilityValue(store.currentMic)
                        .accessibilityIdentifier("mic_device")
                }
            }
        }
        appStyles
        Text(SettingMeta.groupLabel("paste.paste_at_cursor")).sectionTitle(compact ? LayoutSize.control : Space.setup)
        VStack(spacing: 0) {
            row(SettingMeta.label("paste.paste_at_cursor"), nil, EditorSize.option) {
                Segments(items: DeliveryChoice.allCases, selection: store.deliveryChoice, label: SettingMeta.label("paste.paste_at_cursor"))
                    .frame(width: WorkspaceSize.insertion)
                    .accessibilityIdentifier("paste.paste_at_cursor")
            }
            Rule()
            row(SettingMeta.label("paste.restore_clipboard")) {
                Toggle(SettingMeta.label("paste.restore_clipboard"), isOn: store.binding(\.paste.restoreClipboard))
                    .disabled(!store.settings.paste.pasteAtCursor)
                    .accessibilityIdentifier("paste.restore_clipboard")
            }
        }
        Text(SettingMeta.groupLabel("launch_at_login")).sectionTitle(compact ? LayoutSize.control : Space.setup)
        VStack(spacing: 0) {
            row(SettingMeta.label("launch_at_login")) {
                Toggle(SettingMeta.label("launch_at_login"), isOn: Binding(get: { store.settings.launchAtLogin },
                                                        set: { value in Task { await store.login(value) } }))
                    .accessibilityIdentifier("launch_at_login")
            }
            Rule()
            row(SettingMeta.label("sounds")) {
                Toggle(SettingMeta.label("sounds"), isOn: store.binding(\.sounds))
                    .accessibilityIdentifier("sounds")
            }
        }
        updates
    }

    @ViewBuilder private var updates: some View {
        Text(SettingMeta.groupLabel("updates.channel")).sectionTitle(compact ? LayoutSize.control : Space.setup)
        VStack(spacing: 0) {
            row("Version", store.buildInfo.summary, EditorSize.detail) {
                Text(store.buildInfo.channelLabel).pill()
            }
            Rule()
            row(SettingMeta.label("updates.channel"),
                SettingMeta.help("updates.channel"),
                EditorSize.detail) {
                Segments(items: UpdateChannelChoice.allCases, selection: store.updateChannelChoice,
                         label: SettingMeta.label("updates.channel"))
                    .frame(width: EditorSize.policy)
                    .accessibilityIdentifier("updates.channel")
            }
            Rule()
            row(SettingMeta.label("updates.auto_check"),
                store.buildInfo.isDev
                    ? "Development builds only check when you choose Check now."
                    : SettingMeta.help("updates.auto_check"),
                EditorSize.detail) {
                Toggle(SettingMeta.label("updates.auto_check"), isOn: store.binding(\.updates.autoCheck))
                    .accessibilityIdentifier("updates.auto_check")
            }
            Rule()
            row(CoreCopy.updateCheck, store.updateState.line, EditorSize.detail) {
                UpdateActions(offersCheck: true)
            }.id(Self.updateRow)
        }
    }

    @ViewBuilder private var appStyles: some View {
        Text(SettingMeta.groupLabel("app_styles.enabled")).sectionTitle(compact ? LayoutSize.control : Space.setup)
        VStack(spacing: 0) {
            row(SettingMeta.label("app_styles.enabled"), SettingMeta.help("app_styles.enabled"),
                EditorSize.detail) {
                Toggle(SettingMeta.label("app_styles.enabled"), isOn: store.binding(\.appStyles.enabled))
                    .accessibilityIdentifier("app_styles.enabled")
            }
            if store.settings.appStyles.enabled {
                Rule()
                HStack(spacing: Space.row) {
                    Text("Apps")
                    Spacer()
                    Text("Style").frame(width: EditorSize.policy)
                    Text("Use").frame(width: LayoutSize.toggle.width)
                }.captionLabel().frame(height: Space.group)
                let rules = store.settings.appStyles.rules
                ForEach(rules.filter { !$0.builtIn } + rules.filter(\.builtIn), id: \.id) { rule in
                    Rule()
                    row(rule.name, rule.examples, rule.builtIn ? EditorSize.detail : EditorSize.option) {
                        if !rule.builtIn {
                            Button("Remove \(rule.name)", systemImage: "minus.circle") { store.removeRule(rule.id) }
                                .buttonStyle(QuietButton()).labelStyle(.iconOnly)
                        }
                        Picker("Style for \(rule.name)", selection: store.ruleStyle(rule)) {
                            ForEach(Style.allCases, id: \.self) { Text($0.name).tag($0) }
                        }.toggleStyle(.automatic).frame(width: EditorSize.policy).disabled(!rule.enabled)
                        Toggle("Use a style for \(rule.name)", isOn: store.ruleEnabled(rule))
                            .padding(.leading, Space.small)
                            .help(rule.enabled ? "Turn off this rule" : "Turn on this rule")
                    }
                }
                Rule()
                row("Add an app", "Choose an open app to give it its own style.", EditorSize.detail) {
                    Menu("Choose app") {
                        let candidates = StyleCandidate.running(excluding: rules)
                        if candidates.isEmpty { Text("No other open apps") }
                        ForEach(candidates) { app in Button(app.name) { store.addRule(for: app) } }
                    }.menuStyle(.button).fixedSize()
                }
            }
        }
    }

    @ViewBuilder private var privacy: some View {
        Text("Permissions").sectionTitle(compact ? LayoutSize.control : Space.group)
        VStack(spacing: 0) {
            ForEach(store.engine.isDemo ? [.microphone, .accessibility] : PermissionKind.allCases, id: \.self) { kind in
                if kind != .microphone { Rule() }
                row(kind.rawValue, kind == .microphone ? "Lets Onset hear you while you dictate." :
                        kind == .accessibility ? "Lets Onset insert text into the active app." : "Allows shortcuts without Accessibility.", EditorSize.detail) {
                    if store.permissions[kind] == .granted { Label("Allowed", systemImage: "checkmark").foregroundStyle(Onset.secondary) }
                    else {
                        Button(store.permissionAction(kind)) { Task { await store.request(kind) } }
                            .accessibilityLabel(store.permissionAction(kind, includeName: true))
                    }
                }
            }
        }
        Text(SettingMeta.groupLabel("history.retention_days")).sectionTitle(compact ? LayoutSize.control : Space.group)
        row(SettingMeta.label("history.retention_days"), SettingMeta.help("history.retention_days"), EditorSize.detail) {
            Picker("History retention", selection: Binding(
                get: { store.settings.history.enabled ? store.settings.history.retentionDays ?? 0 : UInt32.max },
                set: { days in store.update {
                    $0.history.enabled = days != .max
                    $0.history.retentionDays = days == 0 || days == .max ? nil : days
                }}
            )) {
                Text("Don’t save").tag(UInt32.max)
                ForEach([UInt32(1),7,30,90], id: \.self) { Text($0 == 1 ? "1 day" : "\($0) days").tag($0) }
                Text("Forever").tag(UInt32(0))
            }.frame(width: EditorSize.policy)
                .accessibilityIdentifier("history.retention_days")
        }.accessibilityElement(children: .contain).accessibilityIdentifier("history.enabled")
        Text(SettingMeta.groupLabel("warm.unload_after_idle_secs")).sectionTitle(compact ? LayoutSize.control : Space.group)
        VStack(spacing: 0) {
            row("Speech model", nil, EditorSize.option) {
                Segments(items: ModelMemory.allCases, selection: Binding(
                    get: { store.settings.warm.unloadAfterIdleSecs == nil ? .keep : .unload },
                    set: { value in store.update { $0.warm.unloadAfterIdleSecs = value == .unload ? 300 : nil } }
                ), label: "Speech model memory").frame(width: EditorSize.memory)
            }
            if store.settings.warm.unloadAfterIdleSecs != nil {
                Rule()
                row(SettingMeta.label("warm.unload_after_idle_secs"), SettingMeta.help("warm.unload_after_idle_secs"), EditorSize.detail) {
                    Picker(SettingMeta.label("warm.unload_after_idle_secs"), selection: store.binding(\.warm.unloadAfterIdleSecs)) {
                        ForEach([UInt32(1),5,10,30], id: \.self) { Text($0 == 1 ? "1 minute" : "\($0) minutes").tag(Optional($0 * 60)) }
                    }.frame(width: EditorSize.policy)
                        .accessibilityIdentifier("warm.unload_after_idle_secs")
                }
            }
        }
    }

    private var privacyFooter: some View {
        HStack {
            Label("Audio never leaves this Mac.", systemImage: "lock").muted()
            Spacer()
            Menu("Open System Settings ↗") {
                ForEach(PermissionKind.allCases, id: \.self) { kind in
                    Button(kind.rawValue) { store.perform { try $0.openSettings(kind) } }
                }
            }.menuStyle(.borderlessButton).fixedSize().tint(Onset.secondary)
        }.frame(height: Space.block)
    }

    @ViewBuilder private var about: some View {
        HStack(spacing: Space.menu) {
            Brand(size: Space.block)
            VStack(alignment: .leading, spacing: Space.unit) {
                Text("Onset").font(.system(size: TypeSize.brand, weight: .bold))
                Text("Free, open-source dictation for Mac.").font(.system(size: TypeSize.label)).muted()
            }
        }.padding(.vertical, Space.row)
        Text("Hold your shortcut to speak. Onset transcribes your voice on this Mac and inserts the words at your cursor. No account or subscription required.")
            .font(.system(size: TypeSize.entry)).lineSpacing(EditorSize.paragraph).frame(width: EditorSize.about, alignment: .leading).padding(.bottom, Space.gap)
        Text("Open source").sectionTitle(compact ? LayoutSize.control : Space.group)
        VStack(spacing: 0) {
            row("Source code", nil, EditorSize.option) {
                Button("View on GitHub ↗") { if let repository { NSWorkspace.shared.open(repository) } }.link().disabled(repository == nil)
                    .help(repository == nil ? "The repository link is unavailable in this build." : "View source code")
            }
            Rule()
            row("Report an issue", nil, EditorSize.option) {
                Button("Open issues ↗") { if let repository { NSWorkspace.shared.open(repository.appending(path: "issues")) } }
                    .link().disabled(repository == nil)
                    .help(repository == nil ? "The issues link is unavailable in this build." : "Open issues")
            }
            Rule()
            row("Open-source licenses", nil, EditorSize.option) { Button("View licenses") { license = true }.link() }
        }
    }

    private var aboutFooter: some View {
        HStack {
            Label("Your audio stays on this Mac.", systemImage: "lock").muted()
            Spacer()
            Button("Privacy settings") { store.tab = .privacy }.link()
        }.frame(height: EditorSize.attribution)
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
                    .action(height: LayoutSize.target).disabled(store.updateState.busy)
            case .unsupportedSchema(_, let releases), .failed(_, let releases):
                Button(CoreCopy.updateOpenReleases + " ↗") {
                    if let url = URL(string: releases) { NSWorkspace.shared.open(url) }
                }.link()
                if offersCheck { check }
            default:
                if offersCheck { check.disabled(store.updateState.busy) }
            }
        }.fixedSize()
    }

    private var check: some View {
        Button("Check now") { store.checkForUpdates() }.buttonStyle(ActionButton())
    }
}

struct LicenseView: View {
    var close: () -> Void
    var body: some View {
        VStack {
            ScrollView {
                if let file = Bundle.main.url(forResource: "LICENSE", withExtension: nil),
                   let text = try? String(contentsOf: file, encoding: .utf8) {
                    Text(text.components(separatedBy: "\n\n").map { $0.replacingOccurrences(of: "\n", with: " ") }
                        .joined(separator: "\n\n")).textSelection(.enabled).padding(.bottom, Space.section)
                } else {
                    Text("The license file is unavailable in this build.").muted()
                }
            }.scrollerInMargin()
            Button("Done") { close() }.keyboardShortcut(.defaultAction)
        }.padding(Space.section).frame(width: EditorSize.sheet, height: EditorSize.licenseHeight)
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
        VStack(alignment: .leading, spacing: EditorSize.gap) {
            Text("Record a shortcut").font(.system(size: TypeSize.section, weight: .bold))
            Text("Press the keys you want to hold while dictating. You’ll use the same shortcut twice for hands-free recording.")
                .lineSpacing(Space.bar).muted().fixedSize(horizontal: false, vertical: true)
            Label(shortcut?.display ?? (invalid ? "Try Right Option or Control and Space" : "Press a shortcut…"),
                  systemImage: "keyboard")
                .frame(maxWidth: .infinity, minHeight: EditorSize.shortcutBox).card(Radius.control)
                .overlay(RoundedRectangle(cornerRadius: Radius.control).strokeBorder(Onset.focus, lineWidth: Space.optical))
            HStack {
                Text("Current shortcut")
                Keycap(text: store.settings.hotkey.display)
                Spacer()
                Text("Esc to cancel").muted()
            }.frame(height: LayoutSize.target)
            Rule()
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.buttonStyle(ActionButton()).keyboardShortcut(.cancelAction)
                Button("Save shortcut") {
                    if let shortcut {
                        store.update { $0.hotkey = shortcut }
                        if store.error == nil { store.showHint(); dismiss() }
                    }
                }.keyboardShortcut(.defaultAction).action().disabled(shortcut == nil)
            }.frame(height: Space.page)
        }.padding(Space.section).frame(width: EditorSize.shortcut).background(Onset.canvas)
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
