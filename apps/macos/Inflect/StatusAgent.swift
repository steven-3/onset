import AppKit
import ApplicationServices
import CoreGraphics
import InflectCore
import ServiceManagement

// The Rust handle, shortcut and downloads live as long as the menu bar item, in this process.
// The window process has the Dock icon, the menu bar and every window. It lives as long as this
// one, and starts over in place when idle, which drops SwiftUI's process-wide rendering caches.
final class StatusAgent: NSObject, NSApplicationDelegate {
    private let engine: any EngineClient
    private let setup: Bool
    private var item: NSStatusItem?
    private let buddyMenu = Buddy.Menu()
    private var offeredBuild: UInt64?
    private var panels: Process?
    /// Not private, so that the check can answer in place of a window process.
    var writer: PipeWriter?
    /// What arrived for the window process while it starts over.
    private var held: [PanelMessage]?
    private var windowOpen = false
    private var quitting = false
    private var failures: [Date] = []
    private lazy var pill = RecordingPill(engine: engine) { [weak self] in self?.show(.chooseModel) }
    private lazy var helper = HelperAgent(engine: engine, pill: pill, agenda: agenda, shots: engine.isDemo ? ScreenshotSample() : SystemScreenshots(),
                                          apps: engine.isDemo ? AppSample() : InstalledApps())
    /// The demo, and a trial with `--made-up-agenda`, leave the calendars of this Mac alone.
    private var agenda: any AgendaSource {
        #if WALKTHROUGH
        if arguments.contains("--made-up-agenda") { return AgendaSample.trial() }
        #endif
        return engine.isDemo ? AgendaSample() : EventKitAgenda()
    }
    private var sounds: RecordingSounds
    private var paused = false
    private var shortcutSuspended = false
    private var hotkeyArmed = false
    /// An update turned the shortcut off to replace the app. Words said now would be lost.
    private var installing = false
    private var armingInFlightCount = 0
    private var armingInFlight: Bool { armingInFlightCount > 0 }
    private var lastStatus: EngineStatus = .noModel
    private lazy var access = AccessReader(read: { [engine] in try await engine.readAccess() },
                                           done: { [weak self] in self?.received($1, number: $0) })
    private var hotkeyArmTask: Task<Void, Never>?
    private var wakeObservers: [NSObjectProtocol] = []
    private var lastArmState: HotkeyArmState?
    private var lastArmReason: String?
    private static let hotkeyArmPollInterval: Duration = .seconds(2)
    #if WALKTHROUGH
    private var showedPanels = false
    #endif
    private var progress: [ModelId: DownloadProgress] = [:]
    private let arguments = CommandLine.arguments
    private lazy var updater: UpdateCoordinator = {
        let status = { [weak self] in self?.lastStatus ?? .noModel }
        let settings = { [weak self] in self?.engine.settings.updates ?? defaultUpdateSettings() }
        let changed = { [weak self] (state: UpdateState) -> Void in
            guard let self else { return }
            send(.event(.updateStateChanged(state)))
            if case .ready(let update) = state, offeredBuild != update.build, engine.settings.helper.talk,
               !windowOpen, !helper.menuOpen, pill.state == nil {
                offeredBuild = update.build
                pill.offerUpdate(update.version)
            }
        }
        let log = { [weak self] (step: FfiUpdateStep, version: String?, reason: String?) -> Void in
            self?.engine.logUpdate(step, version: version, reason: reason)
        }
        guard !engine.isDemo else {
            let outcome = arguments.firstIndex(of: "--update").flatMap { $0 + 1 < arguments.count ? arguments[$0 + 1] : nil }
            return .demo(outcome ?? "current", status: status, settings: settings, onStateChange: changed, onLog: log)
        }
        return UpdateCoordinator(currentStatus: status, currentSettings: settings, onStateChange: changed, onLog: log)
    }()

    private var isUpdateCheckInvocation: Bool {
        #if WALKTHROUGH
        arguments.contains("--apply-update-once")
        #else
        false
        #endif
    }

    private var shouldRunAutoUpdater: Bool {
        !engine.isDemo && !arguments.contains("--verify-live") && !isUpdateCheckInvocation
    }

    init(engine: any EngineClient, setup: Bool) {
        self.engine = engine
        self.setup = setup
        sounds = RecordingSounds(enabled: engine.settings.sounds)
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let item = NSStatusBar.system.statusItem(withLength: LayoutSize.statusItem)
        self.item = item
        item.button?.target = self
        item.button?.action = #selector(menu)
        item.button?.setAccessibilityLabel(Application.name)
        pill.onIndicatorChange = { [weak self] in
            guard let self else { return }
            update(lastStatus)
        }
        pill.onUndo = { [weak self] in self?.send(.event(.learnedWordUndone)) }
        engine.observer = { [weak self] event in self?.receive(event) }
        helper.onChange = { [weak self] state in
            guard let self else { return }
            update(lastStatus)
            send(.event(.helperChanged(state)))
        }
        pill.openUpdate = { [weak self] in self?.menu() }
        helper.openMenu = { [weak self] in self?.menu() }
        helper.openSettings = { [weak self] in self?.show(.helperSettings) }
        #if WALKTHROUGH
        if arguments.contains("--pretend-notch") { ScreenLayout.pretendNotch = CGSize(width: 185, height: 32) }
        if arguments.contains("--verify-live") && !(engine is LiveEngineClient) { exit(1) }
        if arguments.contains("--verify-demo") && !engine.isDemo { exit(1) }
        #endif
        openOnLaunch()
        installWakeObservers()
        update(lastStatus)
        access.refresh()
        listen()
        #if WALKTHROUGH
        if arguments.contains("--apply-update-once") {
            Task { [weak self] in
                await self?.runApplyUpdateOnce()
            }
            return
        }
        #endif
        if shouldRunAutoUpdater, let version = updater.noteFirstStartAfterUpdate() { pill.updated(to: version) }
        updater.startScheduling(enabled: shouldRunAutoUpdater)
        helper.start()
        #if WALKTHROUGH
        if arguments.contains("--helper-trial") {
            helper.obeyInput { [weak self] on in
                self?.pill.receive(.statusChanged(on ? .recording(.hold) : .ready))
            }
        }
        #endif
        if arguments.contains("--record") { engine.playDemo() }
        #if WALKTHROUGH
        if arguments.contains("--verify-live"),
           arguments.contains("--dictate") || arguments.contains("--measure") || arguments.contains("--diagnostics") || arguments.contains("--endurance"),
           let button = item.button {
            Task {
                do {
                    if arguments.contains("--dictate") {
                        try await DictationCheck(engine: engine, button: button,
                                                 showedPanels: { self.showedPanels }, state: { self.pill.state }).run()
                    } else if let at = arguments.firstIndex(of: "--endurance") {
                        try await Endurance(engine: engine).run(arguments.dropFirst(at + 1).first.flatMap { Int($0) } ?? 100)
                    } else if arguments.contains("--diagnostics") {
                        try await runDiagnosticsCheck()
                    } else {
                        try await Latency(engine: engine, button: button, panelPID: { self.panels?.processIdentifier }).run()
                    }
                    NSApp.terminate(nil)
                } catch { print("FAIL", error); exit(1) }
            }
        }
        #endif
    }

    private func openOnLaunch() {
        let event = NSAppleEventManager.shared().currentAppleEvent
        let login = event?.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem ||
            event?.paramDescriptor(forKeyword: keyAELaunchedAsLogInItem) != nil
        // Service Management doesn't promise a login marker. Leave ambiguous starts
        // silent until a reopen request or a switch from another active application.
        guard !isUpdateCheckInvocation else { return }
        let automatic = !engine.isDemo && !arguments.contains("--show") && !arguments.contains("--setup") &&
            (arguments.contains("--quiet") || getppid() != 1 || SMAppService.mainApp.status == .enabled)
        guard !login && !automatic else { startPanels(["--quiet"]); return }

        var options = Array(arguments.dropFirst())
        if setup && !options.contains("--setup") { options.append("--setup") }
        if !setup && !engine.isDemo && !options.contains("--verify-live") && !options.contains("--show") {
            options.append("--show")
        }
        startPanels(options)
    }

    private var shouldArmHotkey: Bool {
        !engine.isDemo && !paused && !shortcutSuspended && !installing && !quitting && !arguments.contains("--verify-live")
            && !isUpdateCheckInvocation
    }

    private static func hasDirectHotkeyPermission() -> Bool {
        AXIsProcessTrusted() || CGPreflightListenEventAccess()
    }

    private func installWakeObservers() {
        guard !engine.isDemo && !arguments.contains("--verify-live")
            && !isUpdateCheckInvocation else { return }
        let center = NSWorkspace.shared.notificationCenter
        wakeObservers = [
            center.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { [weak self] _ in
                Task { @MainActor [weak self] in self?.handleSystemWakeOrSessionActive() }
            },
            center.addObserver(forName: NSWorkspace.sessionDidBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
                Task { @MainActor [weak self] in self?.handleSystemWakeOrSessionActive() }
            },
        ]
        center.addObserver(self, selector: #selector(frontAppChanged(_:)),
                           name: NSWorkspace.didActivateApplicationNotification, object: nil)
        tellEngine(NSWorkspace.shared.frontmostApplication)
    }

    @objc private func frontAppChanged(_ notification: Notification) {
        tellEngine(notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)
    }

    private func tellEngine(_ app: NSRunningApplication?) {
        guard let app else { return }
        engine.appInFront(app.bundleIdentifier, name: app.localizedName ?? "")
    }

    private func removeWakeObservers() {
        let center = NSWorkspace.shared.notificationCenter
        for observer in wakeObservers { center.removeObserver(observer) }
        center.removeObserver(self)
        wakeObservers.removeAll()
    }

    private func recordArmTransition(_ state: HotkeyArmState, reason: String? = nil) {
        guard lastArmState != state || lastArmReason != reason else { return }
        lastArmState = state
        lastArmReason = reason
        engine.logHotkeyArmState(state, reason: reason)
    }

    private func stopHotkeyArmTimer() {
        hotkeyArmTask?.cancel()
        hotkeyArmTask = nil
    }

    private func startHotkeyArmTimerIfNeeded() {
        guard hotkeyArmTask == nil, shouldArmHotkey, !hotkeyArmed else { return }
        hotkeyArmTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: Self.hotkeyArmPollInterval)
                guard !Task.isCancelled, let self else { return }
                self.attemptArmHotkey()
            }
        }
    }

    private func handleArmFailure(_ error: Error, notifyObserver: Bool) {
        hotkeyArmed = false
        let message = error.userMessage
        if !Self.hasDirectHotkeyPermission() {
            recordArmTransition(.waitingForPermission)
        } else {
            let isNewFailure = lastArmState != .failed || lastArmReason != message
            recordArmTransition(.failed, reason: message)
            if notifyObserver && isNewFailure { receive(.error(message)) }
        }
        startHotkeyArmTimerIfNeeded()
    }

    private func attemptArmHotkey() {
        guard shouldArmHotkey, !hotkeyArmed else {
            stopHotkeyArmTimer()
            return
        }
        guard !armingInFlight else { return }

        guard Self.hasDirectHotkeyPermission() else {
            recordArmTransition(.waitingForPermission)
            startHotkeyArmTimerIfNeeded()
            return
        }

        armingInFlightCount += 1
        Task { [weak self] in
            guard let self else { return }
            defer { self.armingInFlightCount -= 1 }
            do {
                try await self.engine.armHotkey()
                guard self.shouldArmHotkey else {
                    try? await self.engine.disarmHotkey()
                    self.hotkeyArmed = false
                    return
                }
                self.hotkeyArmed = true
                self.stopHotkeyArmTimer()
                self.recordArmTransition(.armed)
                let latest = await self.engine.fetchStatus()
                self.lastStatus = latest
                self.update(latest)
            } catch {
                self.handleArmFailure(error, notifyObserver: true)
            }
        }
    }

    private func armHotkeyNow() async throws {
        guard shouldArmHotkey, !hotkeyArmed else {
            stopHotkeyArmTimer()
            return
        }
        armingInFlightCount += 1
        defer { armingInFlightCount -= 1 }
        do {
            try await engine.armHotkey()
            guard shouldArmHotkey else {
                try? await engine.disarmHotkey()
                hotkeyArmed = false
                return
            }
            hotkeyArmed = true
            stopHotkeyArmTimer()
            recordArmTransition(.armed)
            let latest = await engine.fetchStatus()
            lastStatus = latest
            update(latest)
        } catch {
            handleArmFailure(error, notifyObserver: false)
            throw error
        }
    }

    private func handleSystemWakeOrSessionActive() {
        updater.lookNow()
        guard shouldArmHotkey else { return }
        if !hotkeyArmed {
            attemptArmHotkey()
            return
        }
        guard !armingInFlight else { return }
        armingInFlightCount += 1
        Task { [weak self] in
            guard let self else { return }
            defer { self.armingInFlightCount -= 1 }
            do {
                try await self.engine.ensureHotkeyActive()
                guard self.shouldArmHotkey else {
                    try? await self.engine.disarmHotkey()
                    self.hotkeyArmed = false
                    return
                }
                self.hotkeyArmed = true
                self.recordArmTransition(.armed)
            } catch {
                self.handleArmFailure(error, notifyObserver: true)
            }
        }
    }

    private func listen() {
        attemptArmHotkey()
    }

    /// The window process shows this. The shortcut follows what this process knows now, not what
    /// was so when the read began: it stays off while a sheet records one, on pause and on quit.
    private func received(_ access: Access, number: Int) {
        guard !quitting else { return }
        lastStatus = access.status
        update(access.status)
        send(.event(.accessRead(number, access)))
        guard access.hearsKeys, shouldArmHotkey, !hotkeyArmed, !armingInFlight else { return }
        Task {
            do { try await armHotkeyNow() }
            catch {
                var failed = access
                failed.status = lastStatus
                failed.problem = error.userMessage
                send(.event(.accessRead(number, failed)))
            }
        }
    }

    private func update(_ status: EngineStatus) {
        let label: String
        let waiting = helper.state.view.waiting.count
        if case .inserted(let destination, let style) = pill.state {
            buddyMenu.show(nil, on: item?.button)
            label = destination.title(style: style)
            let image = NSImage(systemSymbolName: "checkmark.circle", accessibilityDescription: label)
            image?.isTemplate = true
            item?.button?.image = image
        } else if let (buddy, does) = pill.buddy {
            label = does
            buddyMenu.show(buddy, on: item?.button)
        } else if status == .ready, engine.settings.helper.talk {
            label = paused ? CoreCopy.statusPaused : status.label
            buddyMenu.show(paused ? .sleeping : waiting > 0 ? .waiting : .idle, on: item?.button)
        } else {
            label = paused ? "Paused" : status.label
            buddyMenu.show(nil, on: item?.button)
            item?.button?.image = Glyph(status, paused: paused).image(waiting: waiting > 0)
        }
        let whole = waiting > 0 ? label + " · " + helperWaitingCount(count: UInt64(waiting)) : label
        item?.button?.toolTip = Application.name + " · " + whole
        item?.button?.setAccessibilityValue(whole)
    }

    private func receive(_ event: EngineEvent) {
        pill.receive(event)
        sounds.receive(event)
        switch event {
        case let .statusChanged(status):
            access.statusChanged(status)
            lastStatus = status
            update(status)
        case let .downloadProgress(value):
            switch value.phase {
            case .completed, .failed(message: "cancelled"): progress[value.modelId] = nil
            default: progress[value.modelId] = value
            }
        case .partialText: return
        case .talkStarted, .talk, .chatStarted, .chatEnded, .escape: return helper.receive(event)
        default: break
        }
        send(.event(event))
    }

    @objc private func menu() {
        guard let button = item?.button, let window = button.window else { return }
        show(.menu(window.convertToScreen(button.convert(button.bounds, to: nil))))
    }

    private func send(_ message: PanelMessage) {
        guard held != nil else { writer?.send(message); return }
        // A window process that starts over reads the current state when it needs it.
        if case .event = message { return }
        held?.append(message)
    }

    private func show(_ message: PanelMessage) {
        #if WALKTHROUGH
        showedPanels = true
        #endif
        startPanels()
        send(message)
    }

    /// macOS makes this process the active one when it opens the app. The window process has the
    /// menu bar, so focus always goes on to it.
    private func handFocusOver() {
        guard NSApp.isActive, let panels,
              let app = NSRunningApplication(processIdentifier: panels.processIdentifier) else { return }
        NSApp.yieldActivation(to: app)
        app.activate(from: .current)
    }

    func applicationDidBecomeActive(_ notification: Notification) { handFocusOver() }

    /// macOS sends the request to reopen the app to either process.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        show(.openWindow)
        handFocusOver()
        return false
    }

    func applicationWillTerminate(_ notification: Notification) {
        quitting = true
        removeWakeObservers()
        stopHotkeyArmTimer()
        updater.stop()
        helper.stop()
        if let panels, panels.isRunning { panels.terminate() }
        do { try engine.shutdown() }
        catch { NSLog("Onset shutdown failed: %@", error.userMessage) }
    }

    private func startPanels(_ options: [String] = []) {
        guard panels == nil else { return }
        let process = Process()
        let input = Pipe()
        let output = Pipe()
        process.executableURL = Bundle.main.executableURL
        var flags = ["--panels"] + options
        if engine.isDemo && !flags.contains("--demo") { flags.append("--demo") }
        #if WALKTHROUGH
        if arguments.contains("--check-focus") { flags.append("--check-focus") }
        #endif
        process.arguments = flags
        process.standardInput = input
        process.standardOutput = output
        process.terminationHandler = { [weak self] child in
            DispatchQueue.main.async {
                self?.finished(child)
            }
        }
        do {
            try process.run()
            panels = process
            let writer = PipeWriter(input.fileHandleForWriting)
            self.writer = writer
            readRequests(output.fileHandleForReading, writer: writer)
        } catch {
            NSLog("Could not open Onset: %@", error.localizedDescription)
        }
    }

    private func readRequests(_ file: FileHandle, writer: PipeWriter) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            defer { writer.close() }
            var buffer = Data()
            while true {
                let data = file.availableData
                if data.isEmpty { break }
                buffer.append(data)
                while let end = buffer.firstIndex(of: 10) {
                    let line = buffer[..<end]
                    defer { buffer.removeSubrange(...end) }
                    guard let request = try? JSONDecoder().decode(PanelRequest.self, from: line) else {
                        NSLog("Onset could not decode a panel request.")
                        return
                    }
                    DispatchQueue.main.async { [weak self] in
                        self?.respond(to: request, writer: writer)
                    }
                }
            }
        }
    }

    func respond(to request: PanelRequest, writer: PipeWriter) {
        Task {
            do {
                let response: Data
                switch request.operation {
                case .menuFrame(let frame):
                    if frame != nil { updater.lookNow() }
                    pill.menuFrame = frame
                    helper.menuOpen = frame != nil
                    return
                case .windowOpen(let open):
                    windowOpen = open
                    return
                case .session:
                    response = try JSONEncoder().encode(PanelSession(
                        paused: paused, progress: Array(progress.values), permissions: access.permissions,
                        status: access.permissions == nil ? nil : lastStatus))
                case .refreshAccess(let number):
                    access.refresh(number)
                    return
                case .restarting:
                    // The answer is the last thing the old process reads.
                    response = try JSONEncoder().encode(true)
                    held = []
                case .ready:
                    #if WALKTHROUGH
                    let restarted = held != nil
                    #endif
                    let messages = held ?? []
                    held = nil
                    messages.forEach(send)
                    if NSApp.activationPolicy() == .regular {
                        // It had kept failing, and this process held the Dock icon meanwhile. `failures`
                        // stays: a process that is ready can still crash a moment later.
                        NSApp.mainMenu = nil
                        NSApp.setActivationPolicy(.accessory)
                    }
                    #if WALKTHROUGH
                    if arguments.contains("--reopen"), restarted { item?.button?.performClick(nil) }
                    #endif
                    return
                case .showHint:
                    pill.hint()
                    response = try JSONEncoder().encode(true)
                case .showMenu:
                    guard let item, item.isVisible, let button = item.button, button.window?.isVisible == true,
                          button.image?.isTemplate == true else { throw EngineFailure(message: "Status item unavailable") }
                    button.performClick(nil)
                    response = try JSONEncoder().encode(true)
                case .quit:
                    NSApp.terminate(nil)
                    return
                case .buildInfo:
                    response = try JSONEncoder().encode(updater.buildInfo)
                case .updateState:
                    response = try JSONEncoder().encode(updater.state)
                case .helper:
                    response = try JSONEncoder().encode(helper.state)
                case .askHelper(let request):
                    helper.request(request)
                    response = try JSONEncoder().encode(true)
                case .checkForUpdates:
                    updater.checkNow()
                    response = try JSONEncoder().encode(true)
                case .applyUpdate:
                    Task { [weak agent = self] in
                        await agent?.applyReadyUpdate()
                    }
                    response = try JSONEncoder().encode(true)
                case .beginDictation where installing:
                    throw EngineFailure(message: updater.state.line)
                case .setShortcutSuspended(let suspended):
                    shortcutSuspended = suspended
                    if !arguments.contains("--verify-live") && !engine.isDemo {
                        if suspended {
                            stopHotkeyArmTimer()
                            if hotkeyArmed || armingInFlight {
                                try await engine.disarmHotkey()
                                hotkeyArmed = false
                            }
                            if !paused {
                                recordArmTransition(.suspended)
                            }
                        } else if !paused {
                            if Self.hasDirectHotkeyPermission() {
                                try await armHotkeyNow()
                            } else {
                                recordArmTransition(.waitingForPermission)
                                startHotkeyArmTimerIfNeeded()
                            }
                        }
                    }
                    response = try JSONEncoder().encode(true)
                case .setPaused(let value):
                    paused = value
                    if engine.isDemo {
                        try engine.setPaused(value)
                        update(lastStatus)
                    } else if value {
                        stopHotkeyArmTimer()
                        if !arguments.contains("--verify-live") {
                            try await engine.disarmHotkey()
                            hotkeyArmed = false
                        }
                        recordArmTransition(.paused)
                        update(lastStatus)
                    } else if shortcutSuspended {
                        stopHotkeyArmTimer()
                        recordArmTransition(.suspended)
                        update(lastStatus)
                    } else if shouldArmHotkey {
                        do {
                            try await armHotkeyNow()
                        } catch {
                            update(lastStatus)
                            throw error
                        }
                    } else {
                        update(lastStatus)
                    }
                    response = try JSONEncoder().encode(true)
                default:
                    response = try await request.operation.execute(on: engine)
                    if case .updateSettings(let value) = request.operation {
                        sounds.enabled = value.sounds
                        updater.settingsChanged(value.updates, allowAutoSchedule: shouldRunAutoUpdater)
                        helper.settingsChanged()
                    }
                }
                writer.send(PanelMessage.result(request.id, response))
            } catch {
                writer.send(PanelMessage.failure(request.id, error.userMessage))
            }
        }
    }

    private func finished(_ child: Process) {
        guard panels === child else { return }
        panels = nil
        pill.menuFrame = nil
        helper.menuOpen = false
        writer = nil
        held = nil
        windowOpen = false
        if shortcutSuspended {
            shortcutSuspended = false
            listen()
        } else if shouldArmHotkey {
            attemptArmHotkey()
        }
        #if WALKTHROUGH
        if arguments.contains("--verify-demo") || arguments.contains("--verify-live") {
            if child.terminationStatus != 0 { exit(1) }
            if !arguments.contains("--remain") { NSApp.terminate(nil) }
            return
        }
        #endif
        guard !quitting, !isUpdateCheckInvocation else { return }
        // The Dock icon went with the process. Bring both back, without a window.
        failures = failures.filter { $0.timeIntervalSinceNow > -60 } + [Date()]
        if failures.count < 3 { startPanels() }
        guard panels == nil else { return }
        // It keeps failing. Hold the Dock icon here, so that Onset can still be opened and quit.
        NSApp.mainMenu = Application.quitMenu()
        NSApp.setActivationPolicy(.regular)
    }

    @discardableResult
    private func applyReadyUpdate(beforeMoveToTarget: (@Sendable () -> Void)? = nil) async -> Bool {
        // A second click must not turn the shortcut back on under the install of the first.
        guard case .ready = updater.state else { return false }
        let applied = await updater.applyReadyUpdate(
            beforeMoveToTarget: beforeMoveToTarget,
            stopIfNothingWaits: { [weak self] in try await self?.stopIfNothingWaits() ?? false },
            terminateAndRelaunch: { [weak self] in try self?.terminateAndRelaunch(bundleURL: $0) }
        )
        if !applied {
            // The app stays as it is. Arming a shortcut that is still on changes nothing.
            installing = false
            hotkeyArmed = false
            attemptArmHotkey()
        }
        return applied
    }

    private func stopIfNothingWaits() async throws -> Bool {
        installing = true
        let stopped = try await engine.stopIfNothingWaits()
        if stopped { hotkeyArmed = false } else { installing = false }
        attemptArmHotkey()
        return stopped
    }

    private func terminateAndRelaunch(bundleURL: URL) throws {
        // Start the relauncher (or direct launch fallback) BEFORE tearing down the engine so a
        // spawn failure never strands the app running without an engine.
        let panelPID = panels?.processIdentifier
        do {
            try MacBundleApplier.spawnRelauncher(
                bundleURL: bundleURL,
                ownerPID: getpid(),
                panelPID: panelPID,
                showWindow: windowOpen
            )
        } catch let helperError {
            NSLog("Onset relaunch helper failed (%@); launching updated bundle directly", helperError.localizedDescription)
            do {
                try MacBundleApplier.launchBundleDirectly(bundleURL: bundleURL, showWindow: windowOpen)
            } catch let directError {
                throw MacUpdateError.relaunchFailed(
                    "The update was installed, but Onset could not restart automatically (\(helperError.localizedDescription); \(directError.localizedDescription)). Quit and reopen Onset to use the new version."
                )
            }
        }

        quitting = true
        updater.stop()
        removeWakeObservers()
        stopHotkeyArmTimer()

        if let panels, panels.isRunning {
            let pid = panels.processIdentifier
            panels.terminate()
            let deadline = Date().addingTimeInterval(1.0)
            while panels.isRunning && Date() < deadline {
                Thread.sleep(forTimeInterval: 0.05)
            }
            if panels.isRunning {
                kill(pid, SIGKILL)
            }
        }
        do { try engine.shutdown() }
        catch { NSLog("Onset shutdown failed during update: %@", error.userMessage) }
        exit(0)
    }

    #if WALKTHROUGH
    private func runApplyUpdateOnce() async {
        if arguments.contains("--with-panel") {
            startPanels()
            try? await Task.sleep(for: .milliseconds(300))
        }
        var beforeMoveHook: (@Sendable () -> Void)?
        if let idx = arguments.firstIndex(of: "--swap-unpacked-before-move"), idx + 1 < arguments.count {
            let replacementPath = arguments[idx + 1]
            let rootPath = try? updatesDir(dataDir: nil)
            beforeMoveHook = {
                guard let rootPath else { return }
                let fm = FileManager.default
                let candidate = MacBundleApplier.unpackedDirectoryURL(updatesRoot: URL(filePath: rootPath, directoryHint: .isDirectory))
                    .appending(path: "Onset.app", directoryHint: .isDirectory)
                try? fm.removeItem(at: candidate)
                try? fm.copyItem(at: URL(filePath: replacementPath, directoryHint: .isDirectory), to: candidate)
            }
        }

        let state = await updater.performCheckAndStage(manual: true)
        switch state {
        case .upToDate:
            print("UP_TO_DATE")
            NSApp.terminate(nil)
            exit(0)
        case .unsupportedSchema(let schema, let url):
            fputs("UNSUPPORTED_SCHEMA \(schema) \(url)\n", stderr)
            exit(2)
        case .failed:
            fputs("REFUSED \(state.line)\n", stderr)
            exit(1)
        case .ready:
            let applied = await applyReadyUpdate(beforeMoveToTarget: beforeMoveHook)
            if !applied {
                if case .failed = updater.state {
                    fputs("REFUSED \(updater.state.line)\n", stderr)
                } else {
                    fputs("REFUSED apply did not complete (\(updater.state))\n", stderr)
                }
                exit(1)
            }
        default:
            fputs("REFUSED unexpected updater state: \(state)\n", stderr)
            exit(1)
        }
    }

    private func runDiagnosticsCheck() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let engine = engine as? LiveEngineClient,
              let home = env["INFLECT_HOME"], !home.isEmpty,
              let boardName = env["INFLECT_PASTEBOARD"], !boardName.isEmpty,
              let wav = env["INFLECT_AUDIO_WAV"], FileManager.default.fileExists(atPath: wav),
              let duration = env["INFLECT_CHECK_SECONDS"].flatMap(Double.init)
        else { throw EngineFailure(message: "Diagnostics check requires isolated WAV and INFLECT_PASTEBOARD") }

        var settings = engine.settings
        settings.paste = PasteBehavior(pasteAtCursor: false, restoreClipboard: false)
        settings.warm.unloadAfterIdleSecs = 60
        settings.speechModel = "cohere-transcribe-2.0-nano"
        try engine.updateSettings(settings)

        let receive = engine.observer
        defer { engine.observer = receive }
        var failure: String?
        var entry: HistoryEntry?
        engine.observer = { event in
            receive?(event)
            switch event {
            case .error(let message): failure = message
            case .dictationFinished(let value): entry = value
            default: break
            }
        }

        try engine.beginDictation(.hold)
        let releaseAt = ContinuousClock.now + .seconds(duration + 0.15)
        while ContinuousClock.now < releaseAt && failure == nil {
            try await Task.sleep(for: .milliseconds(50))
        }
        try engine.endDictation()
        let deadline = ContinuousClock.now + .seconds(30)
        while entry == nil && failure == nil && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        guard let entry else { throw EngineFailure(message: failure ?? "No finished dictation") }
        if let failure { throw EngineFailure(message: failure) }

        let board = NSPasteboard(name: NSPasteboard.Name(boardName))
        guard board.string(forType: .string) == entry.finalText else {
            throw EngineFailure(message: "Private pasteboard did not receive transcript")
        }

        let snapshot = engine.diagnostics()
        guard snapshot.process == .app,
              snapshot.speechModel == "cohere-transcribe-2.0-nano",
              snapshot.speechModelLoaded,
              let last = snapshot.lastDictation,
              last.outcome == .completed,
              last.audioMs > 0,
              last.releaseToInsertMs != nil,
              last.charCount == UInt32(entry.finalText.unicodeScalars.count),
              last.delivery == .clipboard(reason: nil)
        else {
            throw EngineFailure(message: "Diagnostics snapshot missing expected dictation fields: \(snapshot)")
        }

        let json = try engine.diagnosticsJSON()
        if let outPath = env["INFLECT_DIAGNOSTICS_OUT"], !outPath.isEmpty {
            try json.write(to: URL(filePath: outPath), atomically: true, encoding: .utf8)
        }
        print("final", entry.finalText)
        print("PASS diagnostics snapshot verified, char_count", last.charCount, "release_to_insert_ms", last.releaseToInsertMs ?? 0)

        // Lower idle unload only after reading the snapshot so unload cannot race with the assertion.
        settings.warm.unloadAfterIdleSecs = 1
        try engine.updateSettings(settings)
        let unloadDeadline = ContinuousClock.now + .seconds(5)
        while engine.diagnostics().speechModelLoaded && ContinuousClock.now < unloadDeadline {
            try await Task.sleep(for: .milliseconds(100))
        }
        guard !engine.diagnostics().speechModelLoaded else {
            throw EngineFailure(message: "Speech model did not unload after idle timeout")
        }
    }
    #endif
}
