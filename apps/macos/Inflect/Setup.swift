import SwiftUI

enum SetupStep: Int {
    case welcome = 1, access, model, test, buddy
}

struct Setup: View {
    @Environment(Store.self) private var store
    @State var step = SetupStep.welcome
    @State var selected: ModelId?
    @State var downloading = false
    @State var text = ""
    @State var hasTried = false
    @FocusState private var trialFocused: Bool
    @State private var monitor: Any?
    @State private var pressed: UInt16?
    @State private var lastDown: TimeInterval?
    var meetBuddy: () -> Void = {}
    /// Access came while the user was in System Settings.
    var comeForward: () -> Void = {}
    var finish: () -> Void

    private var models: [ModelSpec] { store.catalog.filter { $0.kind == .speech } }
    private var model: ModelSpec? { models.first { $0.id == selected } ?? store.activeModel ?? models.first { $0.recommended } ?? models.first }
    private var installed: Bool { store.installed.contains { $0.spec.id == model?.id } }
    private var failure: String? {
        if let id = model?.id, case let .failed(message) = store.progress[id]?.phase { return message }
        return nil
    }
    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: Space.section) {
                if step == .welcome { Brand(size: Space.block) }
                switch step {
                case .welcome: welcome
                case .access: access
                case .model: modelChoice
                case .test: test
                case .buddy:
                    BuddyPortrait()
                    heading("Meet \(CoreCopy.buddyName)", "Optional. Hold \(store.settings.helper.talkShortcut.display) to ask about your day or set a reminder.")
                }
                Button(nextTitle, action: advance)
                    .buttonStyle(step == .test && !hasTried && text.isEmpty ? .quiet : .main)
                    .keyboardShortcut(.defaultAction)
                    .accessibilityLabel(step == .access && missing != nil ? store.permissionAction(missing ?? .microphone, includeName: true) : nextTitle)
                    .disabled(step == .model && (model == nil || (downloading && failure == nil && !installed)))
                if step == .access, let other = otherDelivery {
                    Button(other.title) { store.deliveryChoice.wrappedValue = other.choice }.buttonStyle(.quiet)
                        .accessibilityIdentifier("paste.paste_at_cursor")
                }
                if step == .buddy {
                    Button("Finish setup", action: finish).buttonStyle(.quiet).keyboardShortcut(.cancelAction)
                }
            }.padding(.top, GlassToken.ditherHeight).frame(width: LayoutSize.sheet).id(step).transition(.opacity)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            HStack {
                if step == .model && downloading && !installed {
                    Button("Choose another model", systemImage: "chevron.left") { cancel() }.buttonStyle(.quiet).padding(.leading, -Space.gap)
                } else if step != .welcome {
                    Button("Back", systemImage: "chevron.left") {
                        if step == .model && missing == nil { step = .welcome }
                        else { step = SetupStep(rawValue: step.rawValue - 1) ?? .welcome }
                    }.buttonStyle(.quiet).padding(.leading, -Space.gap)
                }
                Spacer()
                Text("Step \(step.rawValue) of \(SetupStep.buddy.rawValue)").muted()
            }.frame(height: LayoutSize.control).padding(Space.section)
        }.frame(width: LayoutSize.setup.width, height: LayoutSize.setup.height)
            .background { WindowGlass() }
            .overlay(alignment: .top) {
                BloodRise().frame(height: GlassToken.ditherHeight).rotationEffect(.degrees(180))
                    .opacity(GlassToken.ditherOpacity)
            }
            .motion(step)
            .motion(downloading)
            .motion(missing)
        .onChange(of: missing) { old, new in
            guard step == .access else { return }
            if new == nil { step = .model }
            if let old, store.permissions[old] == .granted, !NSApp.isActive { comeForward() }
        }
        // macOS does not say when a switch in System Settings changes.
        .task(id: step) {
            while step == .access, !Task.isCancelled {
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
                store.refreshPermissions()
            }
        }
        // Nobody waits at a finished download for a click.
        .onChange(of: installed) {
            if step == .model && downloading && installed { advance() }
        }
        .onChange(of: step) { old, _ in
            if old == .test { stopTrial() }
        }
        .onChange(of: store.lastEntry?.id) {
            if step == .test && (store.engine.isDemo || !store.settings.paste.pasteAtCursor) { text = store.lastEntry?.finalText ?? "" }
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
            else if installed { "Continue" }
            else if downloading { "Downloading…" }
            else { "Download \(model?.size ?? "")" }
        case .test: text.isEmpty && !hasTried ? "Skip test" : "Continue"
        case .buddy: "Set up Buddy"
        }
    }
    private func advance() {
        switch step {
        case .welcome: step = missing == nil ? .model : .access
        case .access:
            if let missing { Task { await store.request(missing) } } else { step = .model }
        case .model:
            guard let model else { return }
            if installed {
                if store.perform({ try $0.selectModel(model.id) }) { step = .test; downloading = false }
            } else {
                downloading = store.perform { try $0.download(model) }
            }
        case .test: step = .buddy
        case .buddy: meetBuddy()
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
        guard Shortcut.parse(event.keyCode, flags: event.modifierFlags) == store.settings.hotkey else {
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
            Text(title).font(Type.page).tracking(DesignTokens.TypeSize.trackingPage * TypeSize.page).accessibilityAddTraits(.isHeader)
            Text(detail).font(Type.entry).foregroundStyle(Onset.secondary)
                .lineSpacing(Type.entryLeading).fixedSize(horizontal: false, vertical: true)
        }.multilineTextAlignment(.center)
    }

    @ViewBuilder private var welcome: some View {
        heading("Dictate anywhere on your Mac", "Hold a key, speak, and let go. " +
                (store.settings.paste.pasteAtCursor ? "Your words appear where you type." : "Your words are ready to paste."))
        Label("Your audio stays on this Mac.", systemImage: "lock").muted()
    }

    private var missing: PermissionKind? {
        store.requiredPermissions.first { store.permissions[$0] != .granted }
    }

    /// The other place for the words, offered where it asks for another permission.
    private var otherDelivery: (title: String, choice: DeliveryChoice)? {
        switch missing {
        case .accessibility: ("Only copy my words instead", .clipboard)
        case .inputMonitoring: ("Type at my cursor instead", .cursor)
        case .microphone, nil: nil
        }
    }

    private var accessTitle: String {
        switch missing {
        case .microphone: "Allow microphone access"
        case .accessibility: "Let Onset type for you"
        case .inputMonitoring: "Let Onset hear your shortcut"
        case nil: "Access granted"
        }
    }

    @ViewBuilder private var access: some View {
        if let missing {
            let why = switch missing {
            case .microphone: "Onset uses the microphone only when you dictate."
            case .accessibility: "macOS calls this Accessibility. Onset uses it to type at your cursor."
            case .inputMonitoring: "macOS calls this Input Monitoring. Your shortcut needs it."
            }
            heading(accessTitle, why)
            Card {
                Label(store.permissionHelp(missing), systemImage: missing == .microphone ? "mic" : "gearshape")
                    .font(Type.label).cardRow()
            }
        } else {
            heading(accessTitle, "You can now try dictation on this Mac.")
        }
    }

    @ViewBuilder private var modelChoice: some View {
        let failed = downloading && failure != nil
        heading(failed ? "Download interrupted" : downloading && installed ? "Your speech model is ready" :
                    downloading ? "Downloading your speech model" : "Choose a speech model",
                failed ? "Try again or choose another speech model." :
                downloading && installed ? "Continue to try your shortcut." :
                downloading ? "Setup goes on by itself when it is done." :
                    "It turns your voice into text on this Mac. You can switch later.")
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
        } else if let model {
            Card {
                SettingRow(model.name, help: model.facts) {
                    MenuButton(CoreCopy.modelsSpeech, value: CoreCopy.modelChange) {
                        ForEach(models) { item in
                            Button {
                                selected = item.id
                            } label: {
                                let name = [item.name, item.bestFor, item.size].compactMap { $0 }.joined(separator: " · ")
                                if item.id == model.id { Label(name, systemImage: "checkmark") }
                                else { Text(name) }
                            }
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder private var test: some View {
        let arrived = store.lastEntry.map { !$0.finalText.isEmpty && text.contains($0.finalText) } ?? false
        let heard = arrived || hasTried
        heading(heard ? "You’re ready to dictate" : "Try your shortcut",
                heard ? "Use the shortcut in any app." : "Hold \(store.settings.hotkey.display), say a sentence, then let go.")
        TextEditor(text: $text).editorNavigation().focused($trialFocused).onAppear { trialFocused = true }
            .onChange(of: arrived) { if arrived { hasTried = true } }
            .accessibilityLabel("Test dictation").fieldArea().frame(height: LayoutSize.textArea)
            .overlay(alignment: .bottomTrailing) {
                if !text.isEmpty {
                    Button("Clear field", systemImage: "xmark") { text = "" }.buttonStyle(.icon).help("Clear field").padding(Space.unit)
                }
            }
        Card {
            ShortcutRow()
        }
    }
}
