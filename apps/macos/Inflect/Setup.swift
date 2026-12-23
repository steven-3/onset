import SwiftUI

enum SetupStep: Int {
    case welcome = 1, access, model, test
}

private struct SelectedModelBounds: PreferenceKey {
    static let defaultValue: Anchor<CGRect>? = nil
    static func reduce(value: inout Anchor<CGRect>?, nextValue: () -> Anchor<CGRect>?) {
        value = value ?? nextValue()
    }
}

struct Setup: View {
    @Environment(Store.self) private var store
    @State var step = SetupStep.welcome
    @State var selected: ModelId?
    @State var downloading = false
    @State var text = ""
    @State private var recording = false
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
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: Space.tight) {
                Brand(size: TypeSize.blocker)
                Text("Onset").font(Type.section).tracking(-TypeSize.section * 0.03)
                Spacer()
                Text("Step \(step.rawValue) of 4").font(Type.body).muted()
            }.frame(height: Space.large).padding(.top, Space.block)
            VStack(alignment: .leading, spacing: 0) {
                switch step {
                case .welcome: welcome
                case .access: access
                case .model: modelChoice
                case .test: test
                }
            }.id(step).transition(.opacity)
                .padding(.top, Space.page).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            Rule()
            HStack {
                switch step {
                case .welcome: Text("Free and open source. No account required.").muted()
                case .model where downloading && !installed:
                    Button("Choose another model", systemImage: "chevron.left") { cancel() }.link()
                default:
                    Button("Back", systemImage: "chevron.left") {
                        step = SetupStep(rawValue: step.rawValue - 1) ?? .welcome
                    }.buttonStyle(ActionButton())
                }
                Spacer()
                Button { advance() } label: {
                    Text(nextTitle).frame(minWidth: WorkspaceSize.row)
                }.action(height: LayoutSize.primary).keyboardShortcut(.defaultAction)
                    .disabled((step == .access && missing != nil) ||
                              (step == .model && (model == nil || (downloading && failure == nil && !installed))))
            }.frame(height: LayoutSize.header)
        }.padding(.horizontal, Space.setup).frame(width: LayoutSize.setup.width, height: LayoutSize.setup.height)
            .background(Onset.canvas)
            .motion(step)
            .motion(downloading)
        .sheet(isPresented: $recording) { ShortcutRecorder() }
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
                if step != .test || recording { return event }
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
        case .access: "Continue"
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
        case .access: step = .model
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

    @ViewBuilder private var welcome: some View {
        HStack(spacing: Space.section) {
            Brand(size: SetupSize.mark)
            Keycap(text: store.settings.hotkey.display)
            Image(systemName: "arrow.right").font(Type.section).muted().accessibilityHidden(true)
            Text("See you at two.").font(Type.blocker.weight(.medium)).tracking(-TypeSize.blocker * 0.03)
        }.frame(maxWidth: .infinity, minHeight: SetupSize.intro)
            .background(Onset.inset, in: .rect(cornerRadius: Radius.sample))
            .accessibilityElement(children: .ignore).accessibilityLabel("Dictation example. See you at two.")
        heading("Dictate anywhere on your Mac",
                store.settings.paste.pasteAtCursor ? "Hold your shortcut and speak. Release it to put the words at your cursor." :
                    "Hold your shortcut and speak. Release it to copy the words to your clipboard.")
            .padding(.top, Space.menu)
        HStack {
            Text("After dictation").font(Type.label.weight(.medium))
            Spacer()
            Segments(items: DeliveryChoice.allCases, selection: store.deliveryChoice, label: "After dictation")
                .frame(width: WorkspaceSize.insertion)
        }.padding(.top, Space.gap)
        Label("Your audio stays on this Mac.", systemImage: "lock")
            .font(Type.body).muted().padding(.top, Space.menu)
    }

    private func heading(_ title: String, _ detail: String) -> some View {
        VStack(alignment: .leading, spacing: Space.gap) {
            Text(title).font(Type.page).tracking(-TypeSize.page * 0.03).accessibilityAddTraits(.isHeader)
            Text(detail).font(step == .welcome ? Type.intro : Type.entry).foregroundStyle(Onset.secondary)
                .lineSpacing(Space.unit).fixedSize(horizontal: false, vertical: true)
        }.frame(minHeight: SetupSize.heading, alignment: .top)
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
        let detail = paste ? "Onset needs access to your microphone and permission to insert text." :
            "Onset needs access to your microphone and permission to detect your shortcut."
        heading(accessTitle, missing != nil ? detail : paste ? "Onset can hear you and insert text at your cursor." :
                    "Onset can hear you and copy your dictation to the clipboard.")
        ForEach(store.requiredPermissions, id: \.self) { kind in
            let mic = kind == .microphone
            HStack(spacing: Space.row) {
                Image(systemName: mic ? "mic" : "keyboard").font(Type.section)
                    .frame(width: Space.page, height: Space.page).muted().accessibilityHidden(true)
                VStack(alignment: .leading, spacing: Space.tight) {
                    Text(kind.rawValue).font(Type.intro.weight(.semibold))
                    Text(mic ? "Records only while you dictate." :
                            kind == .inputMonitoring ? "Detects your dictation shortcut." :
                            paste ? "Inserts text in the active app." : "Detects your dictation shortcut.")
                        .font(Type.label).muted()
                }
                Spacer()
                if store.permissions[kind] == .granted {
                    Label("Allowed", systemImage: "checkmark").font(Type.label.weight(.medium))
                        .foregroundStyle(Onset.secondary).accessibilityLabel("\(kind.rawValue) allowed")
                } else {
                    Button(store.permissionAction(kind)) { Task { await store.request(kind) } }
                        .buttonStyle(ActionButton(primary: missing == kind, height: LayoutSize.primary))
                        .accessibilityLabel(store.permissionAction(kind, includeName: true))
                        .disabled(!mic && !microphone)
                }
            }.frame(maxWidth: .infinity, minHeight: SetupSize.permission, alignment: .leading)
        }
        if let missing {
            Text(store.permissionHelp(missing)).font(Type.label).foregroundStyle(Onset.secondary)
                .lineSpacing(Space.unit).padding(.top, Space.menu)
        }
    }

    @ViewBuilder private var modelChoice: some View {
        let failed = downloading && failure != nil
        heading(failed ? "Download interrupted" : downloading ? "Speech model download" : "Choose a speech model",
                failed ? "Try again or choose another speech model." :
                downloading && installed ? "Your speech model is ready. Continue to try your shortcut." :
                downloading ? "Once the download finishes, you can try your dictation shortcut." :
                installed ? "Choose a model to use for dictation. You can switch models later." :
                    "Download once. You can switch models later in the Models tab.")
        if downloading, let model {
            HStack(spacing: Space.row) {
                Brand()
                VStack(alignment: .leading, spacing: Space.bar) {
                    Text(model.name).font(.system(size: TypeSize.intro, weight: .semibold))
                        .lineLimit(2).truncationMode(.tail).help(model.name)
                    Text(failed ? model.details : "\(model.language) · \(model.license)").muted()
                }
            }.padding(.top, Space.section).padding(.bottom, LayoutSize.target)
            if let failure {
                Rule()
                ScrollView {
                    Label(failure, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(Onset.danger).textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }.scrollerInMargin().padding(.top, EditorSize.section)
            } else if installed {
                Label("Download complete", systemImage: "checkmark.circle").foregroundStyle(Onset.secondary)
            } else {
                let value = store.progress[model.id]
                HStack {
                    Text(value?.activity ?? "Preparing…").fontWeight(.semibold)
                    Spacer()
                    Text("\(ModelSpec.format(value?.downloadedBytes ?? 0)) of \(model.size)").muted()
                }.frame(height: Space.page)
                ProgressView(value: value?.fraction ?? 0).progressViewStyle(OnsetProgress()).accessibilityLabel("Download progress")
                HStack {
                    Text(value?.percent ?? "…").font(Type.small).foregroundStyle(Onset.secondary)
                    Spacer()
                    if value?.phase == .downloading || value?.phase == .resolving {
                        Button("Cancel download", systemImage: "xmark") { cancel() }.link()
                    }
                }.frame(height: EditorSize.action)
            }
        } else if models.isEmpty {
            ContentUnavailableView("No speech models available", systemImage: "cube")
        } else {
            ScrollView {
                Picker("Speech model", selection: Binding(get: { model?.id }, set: { selected = $0 })) {
                    ForEach(models) { item in
                        HStack(spacing: 0) {
                            Text(item.name).lineLimit(2).truncationMode(.tail).help(item.name)
                                .font(Type.label.weight(.medium)).frame(width: SetupSize.model, alignment: .leading)
                            if item.recommended { Text("Recommended").pill() }
                            Spacer()
                            Text(item.language).muted().frame(width: EditorSize.speechLanguage, alignment: .leading)
                            Text(item.size).font(Type.small).frame(width: SetupSize.bytes, alignment: .trailing)
                        }.frame(width: SetupSize.option, height: WorkspaceSize.wordHeight)
                            .anchorPreference(key: SelectedModelBounds.self, value: .bounds) { item.id == model?.id ? $0 : nil }
                            .contentShape(Rectangle()).tag(Optional(item.id))
                    }
                }.pickerStyle(.radioGroup).labelsHidden().padding(.horizontal, Space.row)
                    .frame(maxWidth: .infinity)
                    .backgroundPreferenceValue(SelectedModelBounds.self) { anchor in
                        if let anchor {
                            GeometryReader { proxy in
                                let row = proxy[anchor]
                                RoundedRectangle(cornerRadius: Radius.row).fill(Onset.selection)
                                    .frame(height: row.height).offset(y: row.minY)
                            }
                        }
                    }
            }.scrollerInMargin()
        }
    }
    @ViewBuilder private var test: some View {
        heading("Try your shortcut", "Hold the shortcut, say a sentence and release it to see your words below.")
        HStack(spacing: Space.gap) {
            Text("Hold to talk").font(Type.label.weight(.medium))
            Spacer()
            Keycap(text: store.settings.hotkey.display)
            Button("Record shortcut") { recording = true }.buttonStyle(ActionButton())
        }.frame(height: WorkspaceSize.wordHeight)
        Rule()
        HStack(spacing: Space.menu) {
            Text("Double-tap for hands-free").font(Type.label.weight(.medium))
            Spacer()
            Text("Press again to stop. Esc cancels.").muted()
            Toggle("Double-tap for hands-free", isOn: store.handsFree).labelsHidden()
        }.frame(height: MenuLayout.shortcut)
        Text("Test dictation").captionLabel().padding(.top, Space.menu)
        TextEditor(text: $text).editorNavigation().focused($trialFocused).onAppear { trialFocused = true }
            .font(.system(size: TypeSize.selected)).scrollContentBackground(.hidden).accessibilityLabel("Test dictation")
            .padding(Space.gap).frame(height: SetupSize.trial)
            .background(Onset.inset, in: .rect(cornerRadius: Radius.control))
            .overlay(RoundedRectangle(cornerRadius: Radius.control).strokeBorder(trialFocused ? Onset.focus : .clear,
                lineWidth: trialFocused ? Space.optical : Space.hairline).allowsHitTesting(false)).padding(.top, Space.inset)
        HStack {
            if !text.isEmpty && text == store.lastEntry?.finalText {
                Label("You’re ready to dictate.", systemImage: "checkmark").foregroundStyle(Onset.secondary)
            }
            Spacer()
            Button("Clear field") { text = "" }.link().disabled(text.isEmpty)
        }.frame(height: Space.block)
    }
}
