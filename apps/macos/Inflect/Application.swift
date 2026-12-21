import SwiftUI

@main
final class Application: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private let arguments = CommandLine.arguments
    let store: Store
    private let setupOnLaunch: Bool
    private static var isolated: Bool { ProcessInfo.processInfo.environment["INFLECT_HOME"] != nil }

    let client: PanelClient
    private init(engine: PanelClient, setup: Bool) {
        client = engine
        store = Store(engine, paused: CommandLine.arguments.contains("--paused"))
        setupOnLaunch = setup
        super.init()
    }
    private var idleExit: Task<Void, Never>?
    private var retiring = false
    private(set) var popover: StatusPopover?
    private(set) var window: NSWindow?
    private var correctionPanel: FloatingPanel?
    private static let panelLinger: Duration = .seconds(60)
    private var escape: Any?
    private var showingSetup = false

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
                case .event(let event): client?.observer?(event)
                case let .menu(frame, signal):
                    let app = NSApp.delegate as? Application
                    app?.store.signal = signal
                    app?.togglePopover(at: frame)
                case .chooseModel:
                    let app = NSApp.delegate as? Application
                    app?.store.modelKind = .speech
                    app?.open(.models)
                case .openWindow: (NSApp.delegate as? Application)?.reopen()
                case .result, .failure: break
                }
            }
            let delegate = Application(engine: client, setup: CommandLine.arguments.contains("--setup"))
            app.delegate = delegate
            withExtendedLifetime(delegate) { app.run() }
            return
        }
        app.setActivationPolicy(.regular)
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
        NSApp.setActivationPolicy(.accessory)
        store.onIndicatorChange = { [weak self] in self?.updateIndicators() }
        updateIndicators()
        // Launch Services starts this bundle in the background. Activate the Dock owner,
        // which yields focus to this process once it is ready to show a window.
        if setupOnLaunch || arguments.contains("--show") {
            NSRunningApplication(processIdentifier: getppid())?.activate()
        }
        if setupOnLaunch { openSetup() }
        else if arguments.contains("--show") { open(.history) }
        else if arguments.contains("--correction") { correction() }
        #if WALKTHROUGH
        if arguments.contains("--check-focus") {
            Task {
                do {
                    try await Task.sleep(for: .seconds(1))
                    try send(.keyDown, key: "w", code: 13, flags: .command)
                } catch { print("FAIL Command-W", error); exit(1) }
            }
        }
        if arguments.contains("--verify-live") { Task { await verifyLive() } }
        if arguments.contains("--verify-demo") { Task { await verify() } }
        #endif
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        store.refreshPermissions()
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if !retiring {
            #if WALKTHROUGH
            if arguments.contains("--verify-demo") || arguments.contains("--verify-live") { return .terminateNow }
            #endif
            client.connection.quit()
            // The owner shuts down the Rust handle and ends this panel process.
            return .terminateLater
        }
        return .terminateNow
    }

    private func retireIfIdle() {
        idleExit?.cancel()
        guard window == nil, popover == nil, store.hud == nil else { return }
        idleExit = Task { [weak self] in
            try? await Task.sleep(for: Self.panelLinger)
            guard let self, !Task.isCancelled, window == nil, popover == nil, store.hud == nil else { return }
            retiring = true
            NSApp.terminate(nil)
        }
    }

    private func updateIndicators() {
        retireIfIdle()
        if let state = store.hud {
            let panel = correctionPanel ?? FloatingPanel(interactive: true)
            correctionPanel = panel
            let host = NSHostingView(rootView: CorrectionView(state: state).onset(store).fixedSize())
            panel.show(host, size: host.fittingSize)
        } else {
            correctionPanel?.hide()
        }
        if let escape { NSEvent.removeMonitor(escape); self.escape = nil }
        if case .correction = store.hud, AXIsProcessTrusted() {
            escape = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { [weak self] event in
                if event.keyCode == 53 { self?.store.dismiss() }
            }
        }
    }

    private func togglePopover(at frame: CGRect) {
        idleExit?.cancel()
        if let popover { popover.toggle(); return }
        store.refreshPermissions()
        let contents = MenuPopover(
            open: { [weak self] in self?.open($0) }, setup: { [weak self] in self?.openSetup() },
            demo: { [weak self] in self?.demo() }, correct: { [weak self] in self?.correction() }
        ).onset(store)
        guard let screen = NSScreen.screens.first(where: { $0.frame.intersects(frame) }) ?? NSScreen.main else { return }
        let panel = StatusPopover()
        panel.onClose = { [weak self] in
            guard let self else { return }
            popover = nil
            client.connection.menuFrame(nil)
            retireIfIdle()
        }
        popover = panel
        panel.present(contents, for: frame, on: screen)
        client.connection.menuFrame(panel.contentViewController?.view.window?.frame)
    }

    @objc private func openSetup() {
        show(setup: true) {
            Setup { [weak self] in
                guard let self else { return }
                if !store.engine.isDemo && !Self.isolated { UserDefaults.standard.set(true, forKey: "CompletedSetup") }
                store.showHint()
                window?.close()
            }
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
            window.title = setup ? "Set up Onset" : "Onset"
            window.titleVisibility = .hidden
            window.titlebarAppearsTransparent = true
            window.minSize = setup ? size : LayoutSize.compactWindow
            let root = content().onset(store).ignoresSafeArea().alert("Onset", isPresented: Binding(
                get: { [store] in store.error != nil }, set: { [store] in if !$0 { store.error = nil } }
            )) { Button("OK") { [store] in store.error = nil } } message: { [store] in Text(store.error ?? "") }
            let host = NSHostingView(rootView: root)
            host.sizingOptions = []
            window.contentView = host
            window.setContentSize(size)
            window.center()
            if !setup { window.setFrameAutosaveName("InflectMain") }
            self.window = window
            NSApp.mainMenu = applicationMenu(setup: setup)
        }
        bringForward()
    }

    private func bringForward() {
        if window?.isMiniaturized == true { window?.deminiaturize(nil) }
        window?.makeKeyAndOrderFront(nil)
        DispatchQueue.main.async { [weak self] in
            guard let window = self?.window else { return }
            NSApp.activate()
            window.makeKeyAndOrderFront(nil)
        }
    }

    func windowWillClose(_ notification: Notification) {
        guard let closed = notification.object as? NSWindow, closed === window else { return }
        window = nil
        closed.contentView = nil
        showingSetup = false
        NSApp.mainMenu = Self.quitMenu()
        // Switching between setup and the workspace replaces the window synchronously.
        Task { [weak self] in
            guard let self, window == nil, NSApp.isActive,
                  let pid: pid_t = try? await client.connection.run(.previousApplication),
                  let app = NSRunningApplication(processIdentifier: pid), window == nil, NSApp.isActive else { return }
            NSApp.yieldActivation(to: app)
            app.activate()
        }
        retireIfIdle()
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

    private func applicationMenu(setup: Bool) -> NSMenu {
        let menu = Self.quitMenu()
        func submenu(_ title: String) -> NSMenu {
            let child = NSMenu(title: title)
            menu.addItem(withTitle: title, action: nil, keyEquivalent: "").submenu = child
            return child
        }
        let file = submenu("File")
        file.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        let edit = submenu("Edit")
        for (title, action, key) in [
            ("Undo", Selector(("undo:")), "z"), ("Redo", Selector(("redo:")), "Z"),
            ("Cut", #selector(NSText.cut(_:)), "x"), ("Copy", #selector(NSText.copy(_:)), "c"),
            ("Paste", #selector(NSText.paste(_:)), "v"), ("Select All", #selector(NSText.selectAll(_:)), "a")
        ] { edit.addItem(withTitle: title, action: action, keyEquivalent: key) }
        if !setup {
            let view = submenu("View")
            for (index, name) in SectionName.allCases.enumerated() {
                let item = view.addItem(withTitle: name.rawValue, action: #selector(navigate(_:)),
                                        keyEquivalent: name == .settings ? "," : String(index + 1))
                item.target = self
                item.tag = index
            }
            view.addItem(withTitle: "Run Setup…", action: #selector(openSetup), keyEquivalent: "").target = self
        }
        return menu
    }
    @objc private func navigate(_ sender: NSMenuItem) { open(SectionName.allCases[sender.tag]) }

    func demo() {
        guard store.engine.isDemo else { return }
        popover?.performClose(nil)
        store.engine.playDemo()
    }
    private func correction() {
        popover?.performClose(nil)
        guard store.engine.isDemo, let entry = store.history.first else { return }
        store.engine.observer?(.correction(entry.id, heard: "note secret", replacement: "NoteSector"))
    }
}
