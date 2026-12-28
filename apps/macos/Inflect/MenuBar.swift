import InflectCore
import SwiftUI

enum Glyph: String, CaseIterable {
    case idle = "Idle", listening = "Listening", working = "Working", attention = "Needs attention"

    init(_ status: EngineStatus, paused: Bool) {
        switch status {
        case .ready: self = paused ? .attention : .idle
        case .recording: self = .listening
        case .needsPermission, .noModel: self = .attention
        default: self = .working
        }
    }

    var image: NSImage {
        let resource = switch self {
        case .idle: "IdleTemplate"
        case .listening: "ListeningTemplate"
        case .working: "ProcessingTemplate"
        case .attention: "ErrorTemplate"
        }
        let image = NSImage(named: resource)!
        image.accessibilityDescription = rawValue
        image.isTemplate = true
        return image
    }

    /// With a small dot at its top right while a thread waits for the user. Every other state has a
    /// mark of its own there.
    func image(waiting: Bool) -> NSImage {
        let plain = image
        guard waiting, self == .idle else { return plain }
        let size = DesignTokens.Layout.waitingDot
        let dotted = NSImage(size: CGSize(width: plain.size.width + size, height: plain.size.height), flipped: false) { rect in
            plain.draw(in: CGRect(origin: .zero, size: plain.size))
            NSColor.black.setFill()
            NSBezierPath(ovalIn: CGRect(x: rect.maxX - size, y: rect.maxY - size, width: size, height: size)).fill()
            return true
        }
        dotted.isTemplate = true
        dotted.accessibilityDescription = plain.accessibilityDescription
        return dotted
    }
}

struct MenuPopover: View {
    @Environment(Store.self) private var store
    private let open: (SectionName) -> Void
    private let setup: () -> Void
    private let demo: () -> Void
    @State private var copied: HistoryId?
    @State private var hover: HistoryId?

    init(open: @escaping (SectionName) -> Void, setup: @escaping () -> Void, demo: @escaping () -> Void) {
        self.open = open
        self.setup = setup
        self.demo = demo
    }

    private var missing: PermissionKind? {
        if case .needsPermission(let kind) = store.status { return kind }
        return nil
    }
    private var blocked: Bool { missing != nil || store.status == .noModel }
    /// Dictation cannot start, and a button of the popover changes that.
    private var stopped: Bool { store.paused || blocked }
    private var updating: Bool {
        switch store.updateState {
        case .idle, .upToDate, .updated: false
        default: true
        }
    }
    private var updateReady: Bool {
        if case .ready = store.updateState { true } else { false }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.card) {
            header
            if updating { update }
            // Both together take no more room than four rows.
            let (waiting, coming) = (store.helper.view.waiting, store.helper.view.coming)
            if !waiting.isEmpty { WaitingThreads(items: waiting, most: coming.isEmpty ? 3 : 2) }
            if !coming.isEmpty { ComingUp(items: Array(coming.prefix(waiting.isEmpty ? 3 : 2))) }
            if blocked && !store.paused { blocker } else { modes }
            if let error = store.error {
                Notice("exclamationmark.triangle", error, tint: Onset.warning, dismiss: ("Dismiss", { store.error = nil })) {}
            }
            if !blocked || store.paused {
                recent
                if let model = store.languageModelOffer { LanguageModelOffer(model: model, compact: true) }
                devices
            }
            footer
        }.padding(Space.row).frame(width: LayoutSize.popover)
            .background(alignment: .topTrailing) {
                BloodDots(shape: .corner).frame(width: GlassToken.cornerWidth / 3, height: GlassToken.cornerHeight / 2)
                    .clipShape(.rect(topTrailingRadius: Radius.window, style: .continuous))
            }
            .glass(.popover, in: .rect(cornerRadius: Radius.window))
            .motion(store.paused)
            .motion(missing)
            .motion(store.languageModelOffer?.id)
            .motion(store.helper.view.waiting.map(\.id))
            .motion(store.helper.view.coming)
            .task(id: copied) {
                guard copied != nil else { return }
                try? await Task.sleep(for: .milliseconds(DesignTokens.DurationMs.confirmation))
                if !Task.isCancelled { copied = nil }
            }
    }

    @ViewBuilder private var update: some View {
        let state = store.updateState
        if case .ready(let update) = state {
            Notice("arrow.down.circle", CoreCopy.updateReady, detail: update.version, tint: Onset.text) {
                UpdateActions(install: CoreCopy.updateNow).help(CoreCopy.updateRestarts)
            }
        } else if state.stuck {
            Notice("exclamationmark.triangle", state.line, tint: Onset.warning) {} more: {
                UpdateActions().padding(.leading, Space.menu + Space.inset)
            }
        } else {
            Notice("arrow.down.circle", state.line) { UpdateActions(install: CoreCopy.updateNow) }
        }
    }

    /// The modes, and under them what a dictation started now becomes.
    private var modes: some View {
        VStack(alignment: .leading, spacing: Space.small) {
            ModeBar { open(.modes) }
            Text(store.modeInUse).truncationMode(.middle).font(Type.body).muted().oneLine(store.modeInUse).padding(.leading, Space.unit)
                .accessibilityIdentifier("mode_in_use")
        }
    }

    private var header: some View {
        HStack(spacing: Space.unit) {
            VStack(alignment: .leading, spacing: Space.optical) {
                HStack(spacing: Space.small) {
                    StatusDot(color: store.stateColor)
                    Text(store.availability).font(Type.label.weight(DesignTokens.TypeWeight.semibold))
                }
                if store.paused || !blocked { Text(hint).font(Type.body).muted().oneLine(hint) }
                if !store.paused && !blocked && store.settings.helper.talk {
                    Text(askHint(shortcut: store.settings.helper.talkShortcut.display)).font(Type.body).muted()
                }
            }.accessibilityElement(children: .combine)
            Spacer(minLength: Space.small)
            if store.paused {
                Button("Resume") { store.togglePause() }.buttonStyle(updateReady ? .other : .main)
            } else if !blocked {
                Button("Pause", systemImage: "pause.fill") { store.togglePause() }
                    .buttonStyle(.icon).background(Onset.button, in: Circle()).help("Pause")
                    .disabled(!store.ready || store.microphones.isEmpty || store.activeModel == nil)
            }
            Menu {
                Button("Run setup…", action: setup)
                if store.engine.isDemo {
                    Divider()
                    Button("Demo dictation", action: demo).keyboardShortcut("d")
                }
            } label: { Label("Onset options", systemImage: "ellipsis") }
                .menuStyle(.button).menuIndicator(.hidden).buttonStyle(.icon).fixedSize()
                .background(Onset.button, in: Circle())
                .accessibilityLabel("Onset options")
        }.padding(.leading, Space.unit)
    }

    private var hint: String {
        if store.paused { return "Resume Onset to use the shortcut." }
        let hold = shortcutHint(shortcut: store.settings.hotkey.display, activation: store.settings.activation)
        return store.handsFree.wrappedValue ? hold + " · Double-tap locks" : hold
    }

    private var blocker: some View {
        let installed = store.installed.contains { $0.spec.kind == .speech }
        return Card {
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(missing.map { $0 == .microphone ? "Allow microphone access" : "Enable \($0.rawValue)" } ?? "Choose a speech model")
                    .font(Type.label.weight(DesignTokens.TypeWeight.medium))
                Group {
                    if let missing {
                        Text(store.permissionHelp(missing))
                    } else {
                        Text(installed ? "Select an installed model to start dictating." :
                                "Download a model to turn your voice into text on this Mac.")
                    }
                }.font(Type.body).muted().fixedSize(horizontal: false, vertical: true)
                HStack(spacing: Space.small) {
                    if let missing {
                        Button(store.permissionAction(missing)) { Task { await store.request(missing) } }.buttonStyle(updateReady ? .other : .main)
                    } else {
                        Button("Choose model") { store.modelKind = .speech; open(.models) }.buttonStyle(updateReady ? .other : .main)
                    }
                    Button("Open setup", action: setup)
                }.padding(.top, Space.small)
            }.cardRow()
        }
    }

    private var devices: some View {
        let model = store.activeModel?.name ?? CoreCopy.statusNoSpeechModelSelected
        let mic = store.microphones.isEmpty ? "No microphone available" : store.currentMic
        return Card {
            PopoverMenu("Microphone", value: mic, identifier: "microphone") {
                ForEach(store.microphones, id: \.id) { device in
                    Button(device.name) { store.update { $0.micDevice = device.isDefault ? nil : device.id } }
                }
            } label: { device("mic", mic) }.buttonStyle(.row).disabled(store.microphones.isEmpty)
            Rule(inset: Space.gap + LayoutSize.appIconSmall + Space.inset)
            PopoverMenu("Speech model", value: model, identifier: "speech_model") {
                ForEach(store.installed.map(\.spec).filter { $0.kind == .speech }) { item in
                    Button(item.name) { store.perform { try $0.selectModel(item.id) } }
                }
                Button("Manage models…") { store.modelKind = .speech; open(.models) }
            } label: { device("square.3.layers.3d", model) }.buttonStyle(.row)
        }
    }

    private func device(_ symbol: String, _ name: String) -> some View {
        HStack(spacing: Space.inset) {
            Image(systemName: symbol).frame(width: LayoutSize.appIconSmall).muted()
            Text(name).oneLine(name).frame(maxWidth: .infinity, alignment: .leading)
            UpDown()
        }.font(Type.body).padding(.horizontal, Space.gap).frame(height: Space.setup).contentShape(Rectangle())
    }

    private var recent: some View {
        let entries = store.history.prefix(3)
        return VStack(alignment: .leading, spacing: Space.small) {
            if store.settings.history.enabled {
                if entries.isEmpty {
                    Card {
                        Text(store.settings.paste.pasteAtCursor ? CoreCopy.historyEmptyPaste : CoreCopy.historyEmptyCopy)
                            .font(Type.body).muted().cardRow()
                    }
                } else {
                    Card {
                        ForEach(entries) { entry in
                            if entry.id != entries.first?.id { Rule(inset: Space.gap + LayoutSize.appIconSmall + Space.inset) }
                            row(entry)
                        }
                    }
                }
            } else {
                HStack {
                    Text(CoreCopy.historyOff).groupName()
                    Spacer()
                    Button("Privacy settings") { store.tab = .privacy; open(.settings) }.buttonStyle(.textLink)
                }.padding(.horizontal, Space.unit)
            }
        }.motion(entries.map(\.id))
    }

    /// The whole row copies. The symbol takes the place of the time while the pointer is there.
    private func row(_ entry: HistoryEntry) -> some View {
        let done = copied == entry.id
        let points = done || hover == entry.id
        return Button {
            if entry.keptFromPasswordField { open(.history) } else if copyText(entry.finalText) { copied = entry.id }
        } label: {
            HStack(spacing: Space.inset) {
                AppIcon(bundleId: entry.app?.bundleId, size: LayoutSize.appIconSmall)
                if entry.keptFromPasswordField { Image(systemName: "lock").muted() }
                Text(entry.recentText).lineLimit(1).truncationMode(.tail)
                    .foregroundStyle(entry.keptFromPasswordField ? Onset.secondary : Onset.text)
                    .frame(maxWidth: .infinity, alignment: .leading)
                HistoryMark(entry: entry).labelStyle(.iconOnly)
                Text(entry.time).monospacedDigit().muted().fixedSize().opacity(points ? 0 : 1)
                    .overlay(alignment: .trailing) {
                        Image(systemName: entry.keptFromPasswordField ? "chevron.right" : done ? "checkmark" : "doc.on.doc")
                            .foregroundStyle(done ? Onset.success : Onset.secondary).opacity(points ? 1 : 0)
                    }
            }.font(Type.body).padding(.horizontal, Space.gap).frame(height: Space.setup)
        }.buttonStyle(.row)
            .onHover { inside in
                if inside { hover = entry.id } else if hover == entry.id { hover = nil }
            }
            .motion(points, curve: Motion.pointer)
            .accessibilityLabel(entry.recentAccessibilityLabel(time: entry.date.formatted()))
            .accessibilityValue(done ? "Copied" : "")
            .help(entry.recentHelp)
    }

    private var footer: some View {
        HStack(spacing: Space.small) {
            Button("Open Onset") { open(.history) }.buttonStyle(stopped || updateReady ? .other : .main)
                .keyboardShortcut(stopped ? nil : KeyboardShortcut(.return, modifiers: []))
            Button("Settings") { open(.settings) }.keyboardShortcut(",")
            Spacer()
            Button("Quit") { NSApp.terminate(nil) }.buttonStyle(.quiet).keyboardShortcut("q")
        }
    }
}

/// Auto and the built-in modes side by side, and every mode in the menu at the end. A mode of the
/// user's own shows as the value of that menu.
struct ModeBar: View {
    @Environment(Store.self) private var store
    @Namespace private var highlight
    let manage: () -> Void

    var body: some View {
        let picked = store.settings.picked
        let items = [(CoreCopy.modeAuto, ModePick.auto)] + store.settings.modes.filter { !$0.custom }.map { ($0.name, $0.pick) }
        if items.contains(where: { $0.1 == picked }) {
            HStack(spacing: 0) {
                ForEach(items, id: \.1) { name, item in
                    Segment(title: name, active: item == picked, highlight: highlight, wide: true) { store.pick(item) }
                }
                all {
                    UpDown().frame(width: LayoutSize.target, height: LayoutSize.control - 2 * Space.optical).contentShape(Rectangle())
                }.buttonStyle(.bare)
            }.padding(Space.optical).groove().motion(picked)
        } else {
            all {
                HStack(spacing: Space.small) {
                    Text(store.pickedName).truncationMode(.tail).frame(maxWidth: .infinity, alignment: .leading)
                    UpDown()
                }
            }.buttonStyle(.other).help(store.pickedName)
        }
    }

    private func all(@ViewBuilder label: @escaping () -> some View) -> some View {
        PopoverMenu("All modes", value: store.pickedName, identifier: "mode") {
            Picker("Mode", selection: store.pick) {
                Text(CoreCopy.modeAuto).tag(ModePick.auto)
                ForEach(store.settings.modes) { mode in Text(mode.name).tag(mode.pick) }
            }.pickerStyle(.inline)
            Divider()
            Button("Manage modes…", action: manage)
        } label: { label() }
    }
}

private struct UpDown: View {
    var body: some View { Image(systemName: "chevron.up.chevron.down").imageScale(.small).muted().accessibilityHidden(true) }
}

private struct PopoverMenu<Items: View, Label: View>: View {
    let title: String
    let value: String
    let identifier: String
    @ViewBuilder let items: () -> Items
    @ViewBuilder let label: () -> Label

    init(_ title: String, value: String, identifier: String, @ViewBuilder items: @escaping () -> Items,
         @ViewBuilder label: @escaping () -> Label) {
        self.title = title
        self.value = value
        self.identifier = identifier
        self.items = items
        self.label = label
    }

    var body: some View {
        // A menu builds a picker's rows as toggles, and the app's switch style draws no label.
        Menu(content: items, label: label).menuStyle(.button).menuIndicator(.hidden)
            .accessibilityRepresentation {
                Menu(title, content: items).accessibilityValue(value).accessibilityIdentifier(identifier)
            }
            .toggleStyle(.automatic)
    }
}

@Observable final class PopoverMotion {
    static let first: CGFloat = 0.08
    static let enter = DesignTokens.DurationSeconds.popoverEnter
    static let leave = DesignTokens.DurationSeconds.popoverLeave
    var amount: CGFloat = 1
    var origin = UnitPoint.top

    static func scale(_ amount: CGFloat) -> CGFloat { Motion.pressed + (1 - Motion.pressed) * amount }
}

private struct MenuSurface<Content: View>: View {
    let content: Content
    let motion: PopoverMotion

    var body: some View {
        content.fixedSize().scaleEffect(PopoverMotion.scale(motion.amount), anchor: motion.origin)
    }
}

final class StatusPopover: NSPopover, NSPopoverDelegate {
    private var anchor: NSPanel?
    private var outsideClicks: Any?
    private let motion = PopoverMotion()
    private var animation: Task<Void, Never>?
    private var closing = false
    var onClose: (() -> Void)?

    func toggle() {
        if closing { transition(showing: true) }
        else { performClose(nil) }
    }

    func popoverShouldClose(_ popover: NSPopover) -> Bool {
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion { return true }
        if !closing { transition(showing: false) }
        return false
    }

    private func transition(showing: Bool) {
        animation?.cancel()
        closing = !showing
        guard let window = contentViewController?.view.window else { close(); return }
        let start = motion.amount
        let end: CGFloat = showing ? 1 : 0
        let duration = showing ? PopoverMotion.enter : PopoverMotion.leave
        animation = Motion.play(for: duration) { [weak self] fraction in
            guard let self else { return }
            motion.amount = start + (end - start) * Motion.curve.value(at: fraction)
            window.alphaValue = motion.amount
            if fraction == 1 {
                animation = nil
                if !showing { close() }
            }
        }
    }

    @objc private func frontAppChanged(_ notification: Notification) {
        let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
        if let app, app != .current, app.processIdentifier != getppid() { performClose(nil) }
    }

    func popoverDidClose(_ notification: Notification) {
        animation?.cancel()
        NotificationCenter.default.removeObserver(self, name: NSApplication.didResignActiveNotification, object: NSApp)
        NSWorkspace.shared.notificationCenter.removeObserver(self)
        if let outsideClicks { NSEvent.removeMonitor(outsideClicks); self.outsideClicks = nil }
        contentViewController = nil
        anchor?.orderOut(nil)
        anchor = nil
        onClose?()
    }

    func present(_ contents: some View, for item: CGRect, on screen: NSScreen) {
        let frame = ScreenLayout(screen).anchor(for: item)
        behavior = .transient
        delegate = self
        // AppKit's half-second transition cannot retarget on a second click.
        animates = false
        // NSPopover positions its first frame using the controller's current size.
        // Letting SwiftUI grow out of its initial proposal can push the header offscreen.
        let controller = NSHostingController(rootView: MenuSurface(content: contents, motion: motion))
        controller.sizingOptions = [.preferredContentSize]
        controller.preferredContentSize = controller.view.fittingSize
        contentViewController = controller
        contentSize = controller.preferredContentSize

        let anchor = NSPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel],
                             backing: .buffered, defer: false)
        anchor.isOpaque = false
        anchor.backgroundColor = .clear
        anchor.hasShadow = false
        anchor.ignoresMouseEvents = true
        anchor.hidesOnDeactivate = false
        anchor.level = .statusBar
        anchor.setFrame(frame, display: false)
        anchor.orderFrontRegardless()
        self.anchor = anchor
        guard let view = anchor.contentView else { return }
        show(relativeTo: view.bounds, of: view, preferredEdge: .minY)
        guard let window = controller.view.window else { return }
        window.makeKey()
        // After a nested menu tracks, AppKit can skip transient dismissal on deactivation.
        NotificationCenter.default.addObserver(self, selector: #selector(performClose(_:)),
                                               name: NSApplication.didResignActiveNotification, object: NSApp)
        // A popover opened over another app can count as active without a change of the front app, and
        // then nothing resigns when the user switches.
        NSWorkspace.shared.notificationCenter.addObserver(self, selector: #selector(frontAppChanged(_:)),
                                                          name: NSWorkspace.didActivateApplicationNotification, object: nil)
        // Some clicks (including the menu bar) leave this app active. The owner handles its own icon.
        outsideClicks = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown]) { [weak self] event in
            if !item.contains(event.locationInWindow) { self?.performClose(nil) }
        }
        if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            let area = window.convertToScreen(controller.view.convert(controller.view.bounds, to: nil))
            motion.origin = UnitPoint(x: min(1, max(0, (frame.midX - area.minX) / area.width)), y: 0)
            motion.amount = PopoverMotion.first
            window.alphaValue = motion.amount
            transition(showing: true)
        }
    }
}
