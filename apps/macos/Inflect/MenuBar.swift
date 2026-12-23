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
}

struct MenuPopover: View {
    @Environment(Store.self) private var store
    var open: (SectionName) -> Void
    var setup: () -> Void
    var demo: () -> Void
    var correct: () -> Void

    private var missing: PermissionKind? {
        if case .needsPermission(let kind) = store.status { return kind }
        return nil
    }
    private var listening: Bool {
        if case .recording = store.status { return true }
        return false
    }
    private var model: String { store.activeModel?.name ?? CoreCopy.statusNoSpeechModelSelected }
    private var mic: String { store.microphones.isEmpty ? "No microphone available" : store.currentMic }

    var body: some View {
        VStack(spacing: 0) {
            header
            if store.paused {
                VStack(alignment: .leading, spacing: Space.row) {
                    Text("Dictation is paused").font(Type.blocker)
                    Text("Resume to use your shortcut.").foregroundStyle(Onset.secondary)
                    Button("Resume dictation") { store.togglePause() }.action(height: LayoutSize.primary)
                }.frame(maxWidth: .infinity, minHeight: MenuLayout.blocker, alignment: .leading)
            } else if missing != nil || store.status == .noModel {
                blocked
            } else {
                shortcut
                modes(store)
                selectors
                recent
                if let model = store.languageModelOffer {
                    LanguageModelOffer(model: model, compact: true).padding(.bottom, Space.small)
                }
            }
            if let error = store.error { ErrorNotice(message: error) }
            switch store.updateState {
            case .idle, .upToDate, .updated: EmptyView()
            default: updateNotice
            }
            utilities
        }.padding(.horizontal, Space.menu).frame(width: LayoutSize.popover)
            .background(Onset.canvas, in: .rect(cornerRadius: Radius.menu))
            .motion(store.paused)
            .motion(missing)
            .motion(store.languageModelOffer?.id)
    }

    private var header: some View {
        HStack(spacing: Space.small) {
            popoverMenu("Onset options") {
                Button("Open Onset") { open(.history) }
                Button("Run setup…", action: setup)
                if store.engine.isDemo {
                    Divider()
                    Button("Demo dictation", action: demo).keyboardShortcut("d")
                    Button("Demo correction", action: correct).disabled(store.history.isEmpty)
                }
            } label: {
                HStack(spacing: Space.tight) {
                    Brand(size: TypeSize.blocker)
                    Text("Onset").font(Type.section).tracking(-TypeSize.section * 0.03).foregroundStyle(Onset.text)
                    chevron
                }.frame(minHeight: LayoutSize.target)
            }
            Spacer()
            if listening {
                Circle().fill(Onset.accent).frame(width: LayoutSize.dot, height: LayoutSize.dot).accessibilityHidden(true)
            }
            Text(store.availability).font(Type.body).foregroundStyle(listening ? Onset.accent : Onset.muted)
        }.frame(height: MenuLayout.header)
    }

    private var blocked: some View {
        let installed = store.installed.contains { $0.spec.kind == .speech }
        return VStack(alignment: .leading, spacing: Space.gap) {
            Text(missing.map { $0 == .microphone ? "Allow microphone access" : "Enable \($0.rawValue)" } ?? "Choose a speech model")
                .font(Type.blocker)
            Group {
                if let missing {
                    Text(store.permissionHelp(missing))
                } else {
                    Text(installed ? "Select an installed model to start dictating." :
                            "Download a model to turn your voice into text on this Mac.")
                }
            }.font(Type.label).lineSpacing(Space.unit).foregroundStyle(Onset.secondary).fixedSize(horizontal: false, vertical: true)
            HStack {
                if let missing {
                    Button(store.permissionAction(missing)) { Task { await store.request(missing) } }
                        .action(height: LayoutSize.primary)
                } else {
                    Button("Choose model") { store.modelKind = .speech; open(.models) }.action(height: LayoutSize.primary)
                }
                Spacer()
                Button("Open setup", action: setup).buttonStyle(QuietButton())
            }.padding(.top, Space.small)
        }.frame(maxWidth: .infinity, minHeight: MenuLayout.blocker, alignment: .leading)
    }

    private var shortcut: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: Space.tight) { hold; Spacer(minLength: Space.gap); lock.fixedSize() }
            VStack(alignment: .leading, spacing: Space.tight) {
                HStack(spacing: Space.tight) { hold }
                lock
            }.padding(.vertical, Space.gap)
        }.frame(maxWidth: .infinity, minHeight: MenuLayout.shortcut, alignment: .leading)
    }

    @ViewBuilder private var hold: some View {
        Text("Hold").font(Type.label.weight(.medium)).foregroundStyle(Onset.secondary)
        Keycap(text: store.settings.hotkey.display)
        Text(store.settings.paste.pasteAtCursor ? "to talk" : "to copy").font(Type.label.weight(.medium)).foregroundStyle(Onset.secondary)
    }
    @ViewBuilder private var lock: some View {
        if store.handsFree.wrappedValue { Label("Double-tap to lock", systemImage: "lock").font(Type.small).muted() }
    }

    func modes(_ store: Store, at position: CGFloat? = nil) -> some View {
        let items = store.settings.modes.filter { !$0.custom }
        let widths = items.map(MenuLayout.modeWidth)
        let selected = items.firstIndex { $0.id == store.settings.mode }
        return HStack(spacing: Space.unit) {
            if selected != nil {
                ForEach(Array(items.enumerated()), id: \.element.id) { index, item in
                    let active = position.map { Int($0.rounded()) == index } ?? (item.id == store.settings.mode)
                    Button { store.update { $0.mode = item.id } } label: {
                        Text(item.name).font(Type.body.weight(active ? .semibold : .medium))
                            .foregroundStyle(active ? Onset.text : Onset.secondary).oneLine(item.name)
                            .frame(width: widths[index], height: Space.page)
                            .contentShape(Rectangle())
                    }.buttonStyle(QuietButton()).accessibilityAddTraits(active ? .isSelected : [])
                }
            } else {
                Button { open(.modes) } label: {
                    Text(store.currentMode).oneLine(store.currentMode).fontWeight(.medium).foregroundStyle(Onset.text)
                        .padding(.horizontal, Space.inset).frame(maxWidth: .infinity, minHeight: Space.page, alignment: .leading)
                        .selectionFill(true)
                }.buttonStyle(QuietButton()).accessibilityAddTraits(.isSelected)
            }
            Spacer(minLength: 0)
            popoverMenu("All modes", value: store.currentMode, identifier: "mode") {
                Picker("Mode", selection: store.binding(\.mode)) {
                    ForEach(store.settings.modes) { mode in Text(mode.name).tag(mode.id) }
                }.pickerStyle(.inline)
                Divider()
                Button("Manage modes…") { open(.modes) }
            } label: { chevron.frame(width: LayoutSize.target, height: LayoutSize.target).contentShape(Rectangle()) }
        }.background(alignment: .leading) {
            if let selected {
                ModeHighlight(widths: widths, index: position ?? CGFloat(selected))
            }
        }.motion(selected)
            .padding(.horizontal, Space.unit).frame(height: Space.setup).card(Radius.sample)
    }

    private var selectors: some View {
        VStack(spacing: 0) {
            popoverMenu("Speech model", value: model, identifier: "speech_model") {
                ForEach(store.installed.map(\.spec).filter { $0.kind == .speech }) { item in
                    Button(item.name) { store.perform { try $0.selectModel(item.id) } }
                }
                Button("Manage models…") { store.modelKind = .speech; open(.models) }
            } label: { selector("square.3.layers.3d", model) }.help(model)
            popoverMenu("Microphone", value: mic) {
                ForEach(store.microphones, id: \.id) { device in
                    Button(device.name) { store.update { $0.micDevice = device.isDefault ? nil : device.id } }
                }
            } label: { selector("mic", mic) }.disabled(store.microphones.isEmpty).help(mic)
        }.padding(.vertical, Space.gap)
    }

    private var recent: some View {
        let entries = store.history.prefix(2)
        let sameMinute = entries.count == 2 && Calendar.current.isDate(entries[0].date, equalTo: entries[1].date, toGranularity: .minute)
        return VStack(spacing: 0) {
            HStack {
                Text(store.settings.history.enabled ? "Recent" : CoreCopy.historyOff).font(Type.body.weight(.semibold))
                Spacer()
                if store.settings.history.enabled {
                    Button { open(.history) } label: {
                        HStack(spacing: Space.tight) { Text("History"); Image(systemName: "chevron.right") }
                            .frame(minHeight: LayoutSize.target)
                    }.buttonStyle(QuietButton()).keyboardShortcut(.return, modifiers: [])
                } else {
                    Button("Privacy & storage") { store.tab = .privacy; open(.settings) }.link()
                }
            }.font(Type.small.weight(.medium)).frame(height: Space.setup)
            if store.settings.history.enabled && store.history.isEmpty {
                Text(store.settings.paste.pasteAtCursor ? CoreCopy.historyEmptyPaste : CoreCopy.historyEmptyCopy)
                    .foregroundStyle(Onset.muted).frame(maxWidth: .infinity, minHeight: LayoutSize.target, alignment: .leading)
            } else if store.settings.history.enabled {
                ForEach(entries) { entry in
                    Button {
                        if entry.keptFromPasswordField { open(.history) } else { copyText(entry.finalText) }
                    } label: {
                        HStack(spacing: Space.small) {
                            if entry.keptFromPasswordField { Image(systemName: "lock").muted() }
                            Text(entry.recentText).font(Type.body).lineLimit(1).truncationMode(.tail)
                                .foregroundStyle(entry.keptFromPasswordField ? Onset.secondary : Onset.text)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            HistoryMark(status: entry.status).labelStyle(.iconOnly)
                            Text(entry.date, format: sameMinute ? .dateTime.hour().minute().second() : .dateTime.hour().minute())
                                .font(Type.small).muted().fixedSize()
                            Image(systemName: entry.keptFromPasswordField ? "chevron.right" : "doc.on.doc").muted().frame(width: Space.row)
                        }.frame(height: MenuLayout.recent).contentShape(Rectangle())
                    }.buttonStyle(QuietButton())
                        .accessibilityLabel(entry.recentAccessibilityLabel(time: entry.date.formatted()))
                        .help(entry.recentHelp)
                }
            }
        }.padding(.bottom, Space.small)
            .motion(entries.map(\.id))
    }

    private var updateNotice: some View {
        HStack(spacing: Space.small) {
            VStack(alignment: .leading, spacing: Space.optical) {
                if case .ready(let update) = store.updateState {
                    Text("Update ready").font(Type.body.weight(.semibold))
                    Text(update.version).font(Type.small).muted().oneLine(update.version)
                } else {
                    Text(store.updateState.line).font(Type.small).foregroundStyle(Onset.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            Spacer(minLength: Space.small)
            UpdateActions()
        }
        .padding(.horizontal, Space.inset).padding(.vertical, Space.small)
        .card(Radius.row)
        .padding(.bottom, Space.small)
    }

    private var utilities: some View {
        HStack(spacing: Space.section) {
            Button("Settings…", systemImage: "gearshape") { open(.settings) }.keyboardShortcut(",")
            Spacer()
            Button(store.paused ? "Resume" : "Pause", systemImage: store.paused ? "play" : "pause") { store.togglePause() }
                .disabled(!store.paused && (!store.ready || store.microphones.isEmpty || store.activeModel == nil))
            Button("Quit", systemImage: "power") { NSApp.terminate(nil) }.keyboardShortcut("q")
        }.font(Type.body.weight(.medium)).buttonStyle(QuietButton()).frame(height: MenuLayout.footer)
            .overlay(alignment: .top) { Rule() }
    }

    private var chevron: some View { Image(systemName: "chevron.down").font(Type.small).muted().accessibilityHidden(true) }

    private func popoverMenu<Items: View, Label: View>(_ title: String, value: String = "",
                                                      identifier: String? = nil,
                                                      @ViewBuilder items: @escaping () -> Items,
                                                      @ViewBuilder label: () -> Label) -> some View {
        // A menu builds a picker's rows as toggles, and the app's switch style draws no label.
        Menu(content: items, label: label).menuStyle(.button).buttonStyle(QuietButton()).menuIndicator(.hidden)
            .accessibilityRepresentation {
                if let identifier {
                    Menu(title, content: items).accessibilityValue(value).accessibilityIdentifier(identifier)
                } else {
                    Menu(title, content: items).accessibilityValue(value)
                }
            }
            .toggleStyle(.automatic)
    }

    private func selector(_ symbol: String, _ name: String) -> some View {
        HStack(spacing: Space.inset) {
            Image(systemName: symbol).frame(width: Space.row).muted().accessibilityHidden(true)
            Text(name).fontWeight(.medium).oneLine(name)
            Spacer(minLength: 0)
            if symbol == "mic", case .recording = store.status { MicMeter().fixedSize() }
            chevron.fixedSize()
        }.frame(height: Space.group).contentShape(Rectangle())
    }
}

struct ModeHighlight: View {
    let widths: [CGFloat]
    let index: CGFloat

    var body: some View {
        let start = Int(index)
        let fraction = index - CGFloat(start)
        let end = min(start + 1, widths.count - 1)
        let width = widths[start] + (widths[end] - widths[start]) * fraction
        let x = widths.prefix(start).reduce(0, +) + CGFloat(start) * Space.unit
        RoundedRectangle(cornerRadius: Radius.row).fill(Onset.selection)
            .frame(width: width, height: Space.page)
            .offset(x: x + (widths[start] + Space.unit) * fraction)
            .allowsHitTesting(false)
    }
}

@Observable final class PopoverMotion {
    static let first: CGFloat = 0.08
    static let enter = DesignTokens.DurationSeconds.popoverEnter
    static let leave = DesignTokens.DurationSeconds.popoverLeave
    var amount: CGFloat = 1
    var origin = UnitPoint.top

    static func scale(_ amount: CGFloat) -> CGFloat { 0.97 + 0.03 * amount }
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
