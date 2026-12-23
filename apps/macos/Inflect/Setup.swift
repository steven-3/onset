import SwiftUI

enum SetupStep: Int {
    case welcome = 1, access, model, test
}

struct Setup: View {
    @Environment(Store.self) private var store
    @State var step = SetupStep.welcome
    @State var selected: ModelId?
    @State var downloading = false
    @State var text = ""
    @FocusState private var trialFocused: Bool
    @State private var monitor: Any?
    @State private var pressed: UInt16?
    @State private var lastDown: TimeInterval?
    var finish: () -> Void

    private var models: [ModelSpec] { store.catalog.filter { $0.kind == .speech } }
    private var model: ModelSpec? { models.first { $0.id == selected } ?? store.activeModel ?? models.first { $0.recommended } ?? models.first }
    private var installed: Bool { store.installed.contains { $0.spec.id == model?.id } }
    private var microphone: Bool { store.permissions[.microphone] == .granted }
    private var failure: String? {
        if let id = model?.id, case let .failed(message) = store.progress[id]?.phase { return message }
        return nil
    }
    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: Space.section) {
                Brand(size: LayoutSize.appIcon)
                switch step {
                case .welcome: welcome
                case .access: access
                case .model: modelChoice
                case .test: test
                }
                Button(nextTitle, action: advance).buttonStyle(.main).keyboardShortcut(.defaultAction)
                    .accessibilityLabel(step == .access && missing != nil ? store.permissionAction(missing ?? .microphone, includeName: true) : nextTitle)
                    .disabled(step == .model && (model == nil || (downloading && failure == nil && !installed)))
            }.frame(width: LayoutSize.sheet).id(step).transition(.opacity)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            HStack {
                if step == .model && downloading && !installed {
                    Button("Choose another model", systemImage: "chevron.left") { cancel() }.buttonStyle(.quiet)
                } else if step != .welcome {
                    Button("Back", systemImage: "chevron.left") {
                        step = SetupStep(rawValue: step.rawValue - 1) ?? .welcome
                    }.buttonStyle(.quiet)
                }
                Spacer()
                Text("Step \(step.rawValue) of 4").muted()
            }.frame(height: LayoutSize.control).padding(Space.section)
        }.frame(width: LayoutSize.setup.width, height: LayoutSize.setup.height)
            .background(Onset.canvas)
            .motion(step)
            .motion(downloading)
            .motion(missing)
        .onChange(of: step) { old, _ in
            if old == .test { stopTrial() }
        }
        .onChange(of: store.lastEntry?.id) {
            if step == .test && (store.engine.isDemo || !store.settings.paste.pasteAtCursor) { text = store.lastEntry?.finalText ?? "" }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            store.refreshPermissions()
        }
        .onAppear {
            guard store.engine.isDemo else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { event in
                if step != .test || NSApp.keyWindow?.sheetParent != nil { return event }
                return handle(event)
            }
        }
        .onDisappear {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            if step == .test { stopTrial() }
        }
    }
    private func stopTrial() {
        pressed = nil
        lastDown = nil
        if case .recording = store.status { store.perform { try $0.cancelDictation() } }
    }
    private var nextTitle: String {
        switch step {
        case .welcome: "Get started"
        case .access: missing.map { store.permissionAction($0) } ?? "Continue"
        case .model:
            if failure != nil && downloading { "Try again" }
            else if installed || downloading { "Continue" }
            else { "Download \(model?.size ?? "")" }
        case .test: "Finish setup"
        }
    }
    private func advance() {
        switch step {
        case .welcome: step = .access
        case .access:
            if let missing { Task { await store.request(missing) } } else { step = .model }
        case .model:
            guard let model else { return }
            if installed {
                if store.perform({ try $0.selectModel(model.id) }) { step = .test; downloading = false }
            } else {
                downloading = store.perform { try $0.download(model) }
            }
        case .test: finish()
        }
    }
    private func cancel() {
        if let id = model?.id { store.cancelDownload(id) }
        downloading = false
    }
    private func handle(_ event: NSEvent) -> NSEvent? {
        if event.type == .keyUp {
            guard event.keyCode == pressed else { return event }
            pressed = nil
            if store.status == .recording(.hold) { store.perform { try $0.endDictation() } }
            return nil
        }
        if event.keyCode == 53 {
            store.perform { try $0.cancelDictation() }
            pressed = nil
            return nil
        }
        guard Shortcut.parse(key: event.charactersIgnoringModifiers ?? "", flags: event.modifierFlags) == store.settings.hotkey else {
            return event
        }
        if event.isARepeat { return nil }
        pressed = event.keyCode
        let doubleTap = store.handsFree.wrappedValue && event.timestamp - (lastDown ?? -.infinity) < NSEvent.doubleClickInterval
        lastDown = event.timestamp
        if store.status == .recording(.handsFree) {
            store.perform { try $0.endDictation() }
        } else {
            if doubleTap { store.perform { try $0.cancelDictation() } }
            store.perform { try $0.beginDictation(doubleTap ? .handsFree : .hold) }
        }
        return nil
    }

    private func heading(_ title: String, _ detail: String) -> some View {
        VStack(spacing: Space.small) {
            Text(title).font(Type.page).tracking(DesignTokens.TypeSize.pageTracking).accessibilityAddTraits(.isHeader)
            Text(detail).font(Type.entry).foregroundStyle(Onset.secondary)
                .lineSpacing(Type.entryLeading).fixedSize(horizontal: false, vertical: true)
        }.multilineTextAlignment(.center)
    }

    @ViewBuilder private var welcome: some View {
        heading("Dictate anywhere on your Mac",
                store.settings.paste.pasteAtCursor ? "Hold your shortcut and speak. Release it to put the words at your cursor." :
                    "Hold your shortcut and speak. Release it to copy the words to your clipboard.")
        Card {
            SettingItem("paste.paste_at_cursor", plain: true) {
                Segments(items: DeliveryChoice.allCases, selection: store.deliveryChoice, label: SettingMeta.label("paste.paste_at_cursor"))
            }
        }
        Label("Your audio stays on this Mac. Free, open source, no account.", systemImage: "lock").muted()
    }

    private var missing: PermissionKind? {
        store.requiredPermissions.first { store.permissions[$0] != .granted }
    }

    private var accessTitle: String {
        switch missing {
        case .microphone: "Allow microphone access"
        case .accessibility: "Allow text insertion"
        case .inputMonitoring: "Enable Input Monitoring"
        case nil: "Access granted"
        }
    }

    @ViewBuilder private var access: some View {
        let paste = store.settings.paste.pasteAtCursor
        heading(accessTitle, missing.map(store.permissionHelp) ?? (paste ? "Onset can hear you and insert text at your cursor." :
                    "Onset can hear you and copy your dictation to the clipboard."))
        Card {
            ForEach(store.requiredPermissions, id: \.self) { kind in
                if kind != .microphone { Rule() }
                SettingRow(kind.rawValue, help: kind == .microphone ? "Records only while you dictate." :
                        kind == .accessibility && paste ? "Inserts text in the active app." : "Detects your dictation shortcut.") {
                    if store.permissions[kind] == .granted {
                        Label("Allowed", systemImage: "checkmark").foregroundStyle(Onset.secondary)
                            .accessibilityLabel("\(kind.rawValue) allowed")
                    } else { Text("Not allowed yet").muted() }
                }
            }
        }
    }

    @ViewBuilder private var modelChoice: some View {
        let failed = downloading && failure != nil
        heading(failed ? "Download interrupted" : downloading && installed ? "Your speech model is ready" :
                    downloading ? "Downloading your speech model" : "Choose a speech model",
                failed ? "Try again or choose another speech model." :
                downloading && installed ? "Continue to try your shortcut." :
                downloading ? "Once the download finishes, you can try your dictation shortcut." :
                installed ? "Choose a model to use for dictation. You can switch models later." :
                    "It turns your voice into text on this Mac. You can switch later in Models.")
        if downloading, let model {
            Card {
                VStack(alignment: .leading, spacing: Space.gap) {
                    HStack(spacing: Space.row) {
                        VStack(alignment: .leading, spacing: Space.unit) {
                            Text(model.name).font(Type.label).lineLimit(2).help(model.name)
                            Text(model.details).font(Type.body).muted()
                        }.frame(maxWidth: .infinity, alignment: .leading)
                        if installed {
                            Label("Installed", systemImage: "checkmark").font(Type.body).foregroundStyle(Onset.secondary)
                        }
                    }
                    if !installed {
                        ScrollView { ModelDownloadStatus(model: model).frame(maxWidth: .infinity, alignment: .leading) }
                            .scrollerInMargin(Space.row).frame(maxHeight: LayoutSize.textArea).fixedSize(horizontal: false, vertical: true)
                    }
                }.cardRow()
            }
        } else if models.isEmpty {
            Text("No speech models available").muted()
        } else {
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(models) { item in
                        if item.id != models.first?.id { Rule() }
                        choice(item)
                    }
                }.card()
            }.scrollerInMargin(Space.menu).scrollBounceBehavior(.basedOnSize)
        }
    }

    private func choice(_ item: ModelSpec) -> some View {
        let chosen = item.id == model?.id
        return Button { selected = item.id } label: {
            HStack(spacing: Space.gap) {
                VStack(alignment: .leading, spacing: Space.unit) {
                    HStack(spacing: Space.small) {
                        Text(item.name).lineLimit(1).truncationMode(.tail).help(item.name)
                            .font(Type.label.weight(chosen ? DesignTokens.TypeWeight.medium : DesignTokens.TypeWeight.regular))
                        if item.recommended { Text("Recommended").pill() }
                    }
                    Text(item.facts).font(Type.body).muted().lineLimit(1)
                }.frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "checkmark").font(Type.control).opacity(chosen ? 1 : 0)
            }.padding(.horizontal, Space.row).padding(.vertical, Space.inset).contentShape(Rectangle())
        }.buttonStyle(.bare).accessibilityAddTraits(chosen ? .isSelected : [])
    }

    @ViewBuilder private var test: some View {
        heading("Try your shortcut", "Hold the shortcut, say a sentence and release it to see your words below.")
        VStack(alignment: .leading, spacing: Space.small) {
            TextEditor(text: $text).editorNavigation().focused($trialFocused).onAppear { trialFocused = true }
                .accessibilityLabel("Test dictation").fieldArea().frame(height: LayoutSize.textArea)
            HStack {
                if !text.isEmpty && text == store.lastEntry?.finalText {
                    Label("You’re ready to dictate.", systemImage: "checkmark").foregroundStyle(Onset.secondary)
                }
                Spacer()
                Button("Clear field") { text = "" }.buttonStyle(.quiet).padding(.trailing, -Space.gap).disabled(text.isEmpty)
            }
        }
        Card {
            ShortcutRow()
            Rule()
            SettingToggle("activation", store.handsFree)
        }
    }
}
