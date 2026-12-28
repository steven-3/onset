import SwiftUI

@main
final class Application: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private let arguments = CommandLine.arguments
    private let setupOnLaunch: Bool
    /// Another only in the app of build-test-app.sh, so that the two can be told apart.
    static let name = Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String ?? "Onset"
    private static var isolated: Bool { ProcessInfo.processInfo.environment["INFLECT_HOME"] != nil }

    let client: PanelClient
    private init(engine: PanelClient, setup: Bool) {
        client = engine
        setupOnLaunch = setup
        super.init()
    }
    /// The store reads settings, History and models. A process that only holds the Dock icon does without.
    private var loaded: Store?
    var store: Store {
        if let loaded { return loaded }
        let session: PanelSession = (try? client.connection.call(.session)) ?? PanelSession()
        let store = Store(client, session: session)
        loaded = store
        refreshSoon()
        for value in session.progress { client.observer?(.downloadProgress(value)) }
        store.onIndicatorChange = { [weak self] in self?.updateIndicators() }
        return store
    }
    private var refreshing: Task<Void, Never>?
    /// Asks macOS for the permissions once for all that want it now. Behind what the main thread
    /// does already, so that no window waits for it, nor the question which app is in front.
    private func refreshSoon() {
        guard refreshing == nil else { return }
        refreshing = Task { [weak self] in
            await Task.yield()
            guard let self else { return }
            refreshing = nil
            loaded?.refreshPermissions()
        }
    }
    private lazy var menu = MainMenu(self)
    private var tracking = false
    /// The app that was in front before this one, which gets focus back.
    private var previousApp: NSRunningApplication?
    /// A start at login stays silent until the user has been in another app.
    private var opensWhenActivated = false
    private var idleExit: Task<Void, Never>?
    private var focusRequest: Task<Void, Never>?
    private(set) var popover: StatusPopover?
    private(set) var window: NSWindow?
    private var correctionPanel: FloatingPanel?
    private(set) var updateAlert: UpdateAlert?
    private static let panelLinger: Duration = .seconds(60)
    private(set) var showingSetup = false

    static func main() throws {
        signal(SIGPIPE, SIG_IGN)
        let app = NSApplication.shared
        if CommandLine.arguments.contains("--contrast") { try Contrast.report(); return }
        if let index = CommandLine.arguments.firstIndex(where: { ["--render-snapshots", "--render-scenarios", "--render-motion"].contains($0) }) {
            guard index + 1 < CommandLine.arguments.count else { throw CocoaError(.fileNoSuchFile) }
            let folder = URL(filePath: CommandLine.arguments[index + 1], directoryHint: .isDirectory)
            if CommandLine.arguments[index] == "--render-motion" {
                try SnapshotRenderer.motion(to: folder)
            } else if CommandLine.arguments[index] == "--render-scenarios" {
                try SnapshotRenderer.scenarios(to: folder)
            } else {
                try SnapshotRenderer.boards(to: folder)
            }
            return
        }
        #if BEHAVIOR
        Task {
            do { try await Behavior.main(); exit(0) }
            catch { print(error); exit(1) }
        }
        app.run()
        #else
        let demo = CommandLine.arguments.contains("--demo")
        if CommandLine.arguments.contains("--panels") {
            let client = PanelClient(demo: demo)
            client.connection.listen { [weak client] message in
                switch message {
                case .event(let event):
                    // Only a process that has shown something follows events.
                    client?.observer?(event)
                case .menu(let frame): (NSApp.delegate as? Application)?.togglePopover(at: frame)
                case .chooseModel:
                    let app = NSApp.delegate as? Application
                    app?.store.modelKind = .speech
                    app?.open(.models)
                case .helperSettings:
                    (NSApp.delegate as? Application)?.open(.buddy)
                case .openWindow: (NSApp.delegate as? Application)?.reopen()
                case .result, .failure: break
                }
            }
            let delegate = Application(engine: client, setup: CommandLine.arguments.contains("--setup"))
            app.delegate = delegate
            app.setActivationPolicy(.regular)
            withExtendedLifetime(delegate) { app.run() }
            return
        }
        app.setActivationPolicy(.accessory)
        let setup = CommandLine.arguments.contains("--setup") ||
            (!demo && !isolated && !CommandLine.arguments.contains("--show") && !UserDefaults.standard.bool(forKey: "CompletedSetup"))
        let engine: any EngineClient
        if demo {
            let mock = MockEngineClient(setup: setup)
            mock.failNextDownload = CommandLine.arguments.contains("--interrupt")
            engine = mock
        } else {
            do { engine = try LiveEngineClient() }
            catch {
                app.setActivationPolicy(.regular)
                let alert = NSAlert()
                alert.messageText = "Onset could not start"
                alert.informativeText = error.userMessage
                alert.runModal()
                exit(1)
            }
        }
        let delegate = StatusAgent(engine: engine, setup: setup)
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }
        #endif
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        menu.install()
        for (name, open) in [(NSMenu.didBeginTrackingNotification, true), (NSMenu.didEndTrackingNotification, false)] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.tracking = open }
            }
        }
        if let front = NSWorkspace.shared.frontmostApplication, isOther(front) { previousApp = front }
        opensWhenActivated = !arguments.contains("--quiet")
        NSWorkspace.shared.notificationCenter.addObserver(self, selector: #selector(frontAppChanged(_:)),
            name: NSWorkspace.didActivateApplicationNotification, object: nil)
        client.connection.post(.ready)
        if setupOnLaunch { openSetup() }
        else if arguments.contains("--show") { open(.history) }
        #if WALKTHROUGH
        if arguments.contains("--check-focus") {
            Task {
                do {
                    // The probe opens the window, which takes longer on the first start after a build.
                    for _ in 0..<200 where NSApp.keyWindow == nil { try await Task.sleep(for: .milliseconds(50)) }
                    guard NSApp.keyWindow != nil else { return }
                    try await Task.sleep(for: .milliseconds(500))
                    try send(.keyDown, key: "w", code: 13, flags: .command)
                } catch { print("FAIL Command-W", error); exit(1) }
            }
        }
        if arguments.contains("--verify-live") { Task { await verifyLive() } }
        if arguments.contains("--verify-demo") { Task { await verify() } }
        #endif
    }

    private func isOther(_ app: NSRunningApplication) -> Bool {
        app != .current && app.processIdentifier != getppid()
    }

    @objc private func frontAppChanged(_ notification: Notification) {
        guard let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication,
              isOther(app) else { return }
        previousApp = app
        opensWhenActivated = true
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        refreshSoon()
        // Command-Tab and automatic activation after another app quits arrive alike.
        // Give Workspace time to publish the exit. A click on the Dock icon bypasses this wait.
        // Onset can come to the front before it has seen any other app there: that is a person too.
        guard opensWhenActivated, needsWindow else { return }
        let previousApp = previousApp
        Task { [weak self] in
            repeat { try? await Task.sleep(for: .milliseconds(200)) } while self?.tracking == true
            guard let self, NSApp.isActive, needsWindow, previousApp == self.previousApp,
                  previousApp?.isTerminated != true, previousApp?.isHidden != true else { return }
            reopen()
        }
    }

    private var needsWindow: Bool { popover == nil && updateAlert == nil && (window == nil || window?.isMiniaturized == true) }

    func applicationDidResignActive(_ notification: Notification) { startOverWhenIdle() }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        #if WALKTHROUGH
        if arguments.contains("--verify-demo") || arguments.contains("--verify-live") { return .terminateNow }
        #endif
        client.connection.quit()
        // The owner shuts down the Rust handle and ends this process.
        return .terminateLater
    }

    private var idle: Bool { window == nil && popover == nil && updateAlert == nil && loaded?.remembered == nil && !NSApp.isActive }

    /// Drops what the window left in memory. The same process starts over, so its Dock icon stays.
    private func startOverWhenIdle() {
        idleExit?.cancel()
        guard loaded != nil, idle else { return }
        idleExit = Task { [weak self] in
            try? await Task.sleep(for: Self.panelLinger)
            guard let self, !Task.isCancelled, idle, let executable = Bundle.main.executableURL else { return }
            guard (try? client.connection.mayStartOver()) == true else { return }
            var options = ["--panels"] + (client.isDemo ? ["--demo"] : [])
            #if WALKTHROUGH
            if arguments.contains("--reopen") { options += ["--verify-demo", "--cold-menu"] }
            #endif
            client.connection.startOver(executable, options)
            client.connection.post(.ready)
        }
    }

    /// Gives focus and the caret back to the app the user came from.
    private func returnFocus() {
        // Switching between setup and the workspace replaces the window synchronously.
        Task { [weak self] in
            guard let self, window == nil, popover == nil, updateAlert == nil, NSApp.isActive,
                  !NSApp.windows.contains(where: { $0.isVisible && $0.canBecomeMain }),
                  let previousApp, !previousApp.isTerminated else { return }
            NSApp.yieldActivation(to: previousApp)
            previousApp.activate()
        }
    }

    private func updateIndicators() {
        startOverWhenIdle()
        if let term = store.remembered {
            let panel = correctionPanel ?? FloatingPanel(interactive: true)
            correctionPanel = panel
            let host = NSHostingView(rootView: RememberedView(term: term).onset(store).fixedSize())
            panel.show(host, size: host.fittingSize)
        } else {
            correctionPanel?.hide()
        }
    }

    private func togglePopover(at frame: CGRect) {
        idleExit?.cancel()
        if let popover { popover.toggle(); return }
        // Before the popover shows, while the app the user came from is still in front.
        store.lookAtAppInFront()
        // The popover shows what was known.
        refreshSoon()
        let contents = MenuPopover(
            open: { [weak self] in self?.open($0) }, setup: { [weak self] in self?.openSetup() },
            demo: { [weak self] in self?.demo() }
        ).onset(store)
        guard let screen = NSScreen.screens.first(where: { $0.frame.intersects(frame) }) ?? NSScreen.main else { return }
        let panel = StatusPopover()
        panel.onClose = { [weak self] in
            guard let self else { return }
            popover = nil
            // It was shown here. A window opened later must not greet the user with it.
            if window == nil { store.error = nil }
            client.connection.menuFrame(nil)
            returnFocus()
            startOverWhenIdle()
        }
        popover = panel
        panel.present(contents, for: frame, on: screen)
        client.connection.menuFrame(panel.contentViewController?.view.window?.frame)
    }

    func openSetup() {
        show(setup: true) {
            Setup(meetBuddy: { [weak self] in self?.finishSetup(buddy: true) },
                  comeForward: { [weak self] in self?.bringForward() },
                  finish: { [weak self] in self?.finishSetup(buddy: false) })
        }
    }

    private func finishSetup(buddy: Bool) {
        keepSetupDone()
        if buddy {
            store.update { $0.helper.talk = true }
            open(.buddy)
        }
        else {
            store.showHint()
            window?.close()
        }
    }

    private func keepSetupDone() {
        if !store.engine.isDemo && !Self.isolated { UserDefaults.standard.set(true, forKey: "CompletedSetup") }
    }

    /// The store of an open workspace. Setup has no pages.
    var workspace: Store? { window != nil && !showingSetup ? loaded : nil }
    /// Setup and an open sheet are finished first.
    var canNavigate: Bool { !showingSetup && window?.attachedSheet == nil }

    /// Check for Updates… answers in a pop-up of its own and leaves the window as it is.
    func checkForUpdates() {
        idleExit?.cancel()
        store.checkForUpdates()
        if let updateAlert { updateAlert.bringForward(); return }
        updateAlert = UpdateAlert(store) { [weak self] in
            self?.updateAlert = nil
            self?.returnFocus()
            self?.startOverWhenIdle()
        }
    }

    func open(_ section: SectionName) {
        store.section = section
        show(setup: false) { Workspace() }
    }

    private func show(setup: Bool, @ViewBuilder content: () -> some View) {
        popover?.performClose(nil)
        if window != nil && setup != showingSetup { window?.close() }
        if window == nil {
            showingSetup = setup
            let size = setup ? LayoutSize.setup : LayoutSize.window
            var mask: NSWindow.StyleMask = [.titled, .closable, .miniaturizable, .fullSizeContentView]
            if !setup { mask.insert(.resizable) }
            let window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: mask,
                                  backing: .buffered, defer: false)
            window.delegate = self
            window.isReleasedWhenClosed = false
            window.title = setup ? "Set up \(Self.name)" : Self.name
            window.titleVisibility = .hidden
            window.titlebarAppearsTransparent = true
            window.isOpaque = false
            window.backgroundColor = .clear
            window.minSize = setup ? size : LayoutSize.compactWindow
            if !setup {
                // An empty toolbar moves the window buttons down to where the sidebar begins.
                window.toolbar = NSToolbar()
                window.toolbarStyle = .unified
                window.titlebarSeparatorStyle = .none
            }
            let root = content().modifier(ErrorAlert()).onset(store).ignoresSafeArea()
            let host = NSHostingView(rootView: root)
            host.sizingOptions = []
            window.contentView = host
            window.setContentSize(size)
            window.center()
            if !setup { window.setFrameAutosaveName("OnsetWindow") }
            self.window = window
            client.connection.post(.windowOpen(true))
        }
        bringForward()
    }

    private func bringForward() {
        if window?.isMiniaturized == true { window?.deminiaturize(nil) }
        window?.makeKeyAndOrderFront(nil)
        DispatchQueue.main.async { [weak self] in
            guard let self, let window else { return }
            NSApp.activate()
            window.makeKeyAndOrderFront(nil)
            requestFocus()
        }
    }

    /// macOS ignores `activate()` from a process it did not launch itself, as at the start of the app.
    /// Opening the app again through Launch Services gives focus to the resident process, which
    /// hands it over.
    private func requestFocus() {
        guard focusRequest == nil else { return }
        focusRequest = Task { [weak self] in
            defer { self?.focusRequest = nil }
            try? await Task.sleep(for: .milliseconds(50))
            guard let self, window != nil, !NSApp.isActive else { return }
            let options = NSWorkspace.OpenConfiguration()
            options.activates = true
            _ = try? await NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: options)
            // The request comes back as one to reopen the window. Do not answer that with another request.
            try? await Task.sleep(for: .milliseconds(500))
        }
    }

    /// In full screen the empty toolbar would lie over the top of the page.
    func window(_ window: NSWindow, willUseFullScreenPresentationOptions proposed: NSApplication.PresentationOptions)
        -> NSApplication.PresentationOptions { proposed.union([.autoHideToolbar, .autoHideMenuBar]) }

    func windowWillClose(_ notification: Notification) {
        guard let closed = notification.object as? NSWindow, closed === window else { return }
        // Whoever closes setup once dictation works is done with it.
        if showingSetup, loaded?.status == .ready { keepSetupDone() }
        window = nil
        closed.contentView = nil
        showingSetup = false
        client.connection.post(.windowOpen(false))
        returnFocus()
        startOverWhenIdle()
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        reopen()
        return false
    }

    private func reopen() {
        if window == nil { open(.history) }
        else { bringForward() }
    }

    static func quitMenu() -> NSMenu {
        let menu = NSMenu()
        let app = NSMenu(title: "Onset")
        menu.addItem(withTitle: "Onset", action: nil, keyEquivalent: "").submenu = app
        app.addItem(withTitle: "Quit Onset", action: #selector(NSApp.terminate(_:)), keyEquivalent: "q")
        return menu
    }

    func demo() {
        guard store.engine.isDemo else { return }
        popover?.performClose(nil)
        store.engine.playDemo()
    }
}

/// Says in a window what went wrong. A view of its own, because only one that reads `error` in its
/// body notices a new one.
struct ErrorAlert: ViewModifier {
    @Environment(Store.self) private var store

    func body(content: Content) -> some View {
        content.alert("Onset", isPresented: Binding(get: { store.error != nil }, set: { if !$0 { store.error = nil } }),
                      presenting: store.error) { _ in Button("OK") {} } message: { Text($0) }
    }
}
