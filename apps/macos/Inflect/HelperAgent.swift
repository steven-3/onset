import AppKit
import InflectCore

/// What the windows show about the helper. The alert is drawn by the resident process alone.
nonisolated struct HelperState: Codable, Equatable {
    enum Support: String, Codable { case ready, oldSystem, notBuilt }
    var support = Support.ready
    var view = FfiHelperView(machines: [], attempt: nil, notRevoked: false, waiting: [], alert: nil, heldBack: false, wakeAt: nil)
}

nonisolated enum HelperRequest: Codable {
    case connect(String), stopConnecting, disconnect(String), open(String)
}

/// Runs `onset-helper` (docs/HELPER.md) in the resident process, only while a T3 Code is connected or
/// being connected. What to show, and when, the engine decides. This gives it the frames, the time
/// and whether the screen is free.
final class HelperAgent {
    private let engine: any EngineClient
    private let pill: RecordingPill
    private let desk: FfiHelperDesk
    private let program = Bundle.main.bundleURL.appending(path: "Contents/Helpers/onset-helper")
    private(set) var state = HelperState()
    var onChange: ((HelperState) -> Void)?
    var openMenu: (() -> Void)?
    var menuOpen = false { didSet { if menuOpen != oldValue { refresh() } } }

    private var process: Process?
    private var input: FileHandle?
    private var ends: UInt32 = 0
    private var restart: Task<Void, Never>?
    private var wake: Task<Void, Never>?
    private var observers: [(NotificationCenter, NSObjectProtocol)] = []
    /// How long a helper has to run before its end no longer counts as one in a row.
    private static let steady: TimeInterval = 60
    /// Nobody says when a recording of the screen ends, so this asks, only while something is held back.
    private static let watchedAgain: UInt64 = 10_000

    init(engine: any EngineClient, pill: RecordingPill) {
        self.engine = engine
        self.pill = pill
        desk = FfiHelperDesk(servers: engine.helperServers)
        state.support = if !ProcessInfo.processInfo.isOperatingSystemAtLeast(.init(majorVersion: 14, minorVersion: 4, patchVersion: 0)) {
            .oldSystem
        } else if !engine.isDemo && !FileManager.default.isExecutableFile(atPath: program.path) {
            .notBuilt
        } else { .ready }
        pill.onBusyChange = { [weak self] in self?.refresh() }
        pill.onAlertHover = { [weak self] over in
            self?.desk.pointed(over: over, now: Self.now)
            self?.refresh()
        }
        pill.onAlertAction = { [weak self] in self?.perform($0) }
    }

    func start() {
        guard desk.isNeeded() else { return }
        run()
        refresh()
    }

    func stop() {
        restart?.cancel()
        wake?.cancel()
        end()
        unwatch()
    }

    func request(_ request: HelperRequest) {
        guard state.support == .ready, !engine.isDemo else { return }
        switch request {
        case .connect(let address):
            // It reads the state of all machines first.
            let bytes = desk.connect(address: address)
            if process == nil { run() }
            send(bytes)
        case .stopConnecting: send(desk.stopConnecting())
        case .disconnect(let server):
            let running = process != nil
            let bytes = desk.disconnect(server: server)
            engine.saveHelperServers(desk.known())
            // A new one is told when it starts.
            if running { send(bytes) } else { run() }
        case .open(let id): open(id)
        }
        refresh()
        rest()
    }

    private static var now: UInt64 { UInt64(max(0, Date().timeIntervalSince1970 * 1000)) }

    // MARK: The process

    private func run() {
        guard process == nil, state.support == .ready, !engine.isDemo else { return }
        restart?.cancel()
        restart = nil
        let child = Process()
        let (stdin, stdout) = (Pipe(), Pipe())
        child.executableURL = program
        // The sign-ins of a copy with a home of its own stay apart from those of the user's Onset.
        if let home = ProcessInfo.processInfo.environment["INFLECT_HOME"] {
            child.arguments = ["--keychain", "\(appBundleId()).helper \(home)"]
        }
        child.standardInput = stdin
        child.standardOutput = stdout
        let started = Date()
        stdout.fileHandleForReading.readabilityHandler = { [weak self] file in
            let bytes = file.availableData
            if bytes.isEmpty { file.readabilityHandler = nil }
            DispatchQueue.main.async {
                guard let self, self.process === child else { return }
                if bytes.isEmpty { self.ended(after: Date().timeIntervalSince(started)) } else { self.receive(bytes) }
            }
        }
        do { try child.run() } catch {
            NSLog("Onset could not start its helper: %@", error.localizedDescription)
            stdout.fileHandleForReading.readabilityHandler = nil
            ended(after: 0)
            return
        }
        process = child
        input = stdin.fileHandleForWriting
        watch()
        send(desk.started())
    }

    private func send(_ bytes: Data) {
        // Should the helper be gone, the end of its output says so.
        if !bytes.isEmpty { try? input?.write(contentsOf: bytes) }
    }

    private func receive(_ bytes: Data) {
        let orders = desk.receive(bytes: bytes, now: Self.now)
        if let servers = orders.save { engine.saveHelperServers(servers) }
        if let page = orders.open.flatMap(URL.init(string:)) { Self.go(to: page) }
        if orders.restart {
            end()
            ended(after: 0)
            return
        }
        refresh()
        rest()
    }

    /// It ends by itself when its stdin closes.
    private func end() {
        process = nil
        try? input?.close()
        input = nil
    }

    private func ended(after seconds: TimeInterval) {
        end()
        desk.ended()
        ends = seconds < Self.steady ? ends + 1 : 0
        refresh()
        guard desk.isNeeded() else { return unwatch() }
        restart = Task { [weak self, ends] in
            try? await Task.sleep(for: .milliseconds(helperRestartPauseMs(ends: ends)))
            guard !Task.isCancelled, let self, desk.isNeeded() else { return }
            run()
        }
    }

    /// Without a machine to follow nothing stays: no process, no timer, no observer.
    private func rest() {
        guard !desk.isNeeded() else { return }
        restart?.cancel()
        end()
        unwatch()
    }

    // MARK: The screen

    private func watch() {
        guard observers.isEmpty else { return }
        func add(_ center: NotificationCenter, _ name: Notification.Name, _ act: @escaping @MainActor (HelperAgent) -> Void) {
            observers.append((center, center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { if let self { act(self) } }
            }))
        }
        let workspace = NSWorkspace.shared.notificationCenter
        add(workspace, NSWorkspace.didWakeNotification) { agent in
            agent.send(agent.desk.retry())
            agent.refresh()
        }
        for name in [NSWorkspace.screensDidSleepNotification, NSWorkspace.screensDidWakeNotification,
                     NSWorkspace.sessionDidBecomeActiveNotification, NSWorkspace.sessionDidResignActiveNotification] {
            add(workspace, name) { $0.refresh() }
        }
        for name in ["com.apple.screenIsLocked", "com.apple.screenIsUnlocked"] {
            add(DistributedNotificationCenter.default(), Notification.Name(name)) { $0.refresh() }
        }
    }

    private func unwatch() {
        for (center, observer) in observers { center.removeObserver(observer) }
        observers = []
    }

    /// Asks the engine what is on the screen from now on, and shows it.
    func refresh() {
        let now = Self.now
        let away = Self.isAway
        let watched = !away && Self.isWatched
        var view = desk.view(choice: engine.settings.helper.record, free: !pill.busy && !away && !watched, menuOpen: menuOpen, now: now)
        pill.tell(view.alert)
        let again = view.heldBack && watched ? now + Self.watchedAgain : nil
        wake?.cancel()
        wake = [view.wakeAt, again].compactMap(\.self).min().map { time in
            let pause = Duration.milliseconds(Int64(time) - Int64(now))
            return Task { [weak self] in
                // Also counts while the Mac sleeps.
                try? await Task.sleep(for: pause, clock: .continuous)
                if !Task.isCancelled { self?.refresh() }
            }
        }
        // The rest is not for the windows, and would only wake them.
        (view.alert, view.heldBack, view.wakeAt) = (nil, false, nil)
        guard view != state.view else { return }
        state.view = view
        onChange?(state)
    }

    /// Nobody can read an alert now.
    private static var isAway: Bool {
        #if WALKTHROUGH
        if CommandLine.arguments.contains("--alerts-while-locked") { return false }
        #endif
        guard let session = CGSessionCopyCurrentDictionary() as? [String: Any] else { return true }
        return session["CGSSessionScreenIsLocked"] as? Bool == true || session[kCGSessionOnConsoleKey] as? Bool == false ||
            CGDisplayIsAsleep(CGMainDisplayID()) != 0
    }

    /// Somebody records or shares the screen. macOS has no documented question for that. This one is
    /// as old as screen sharing, and without it alerts simply come.
    private static let isWatchedNow: (@convention(c) () -> Bool)? = {
        guard let address = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGSIsScreenWatcherPresent") else { return nil }
        return unsafeBitCast(address, to: (@convention(c) () -> Bool).self)
    }()
    private static var isWatched: Bool { isWatchedNow?() ?? false }

    // MARK: What the user does

    private func perform(_ action: PillView.Action) {
        switch action {
        case .open(let id): open(id)
        case .later: desk.later(now: Self.now)
        case .showWaiting:
            desk.opened()
            openMenu?()
        default: return
        }
        refresh()
    }

    private func open(_ id: String) {
        let link = desk.link(id: id)
        if pill.shows(id) { desk.opened() }
        guard let link, let web = URL(string: link.web) else { return }
        // The app of T3 Code where there is one, else the browser.
        if let app = URL(string: link.app), NSWorkspace.shared.urlForApplication(toOpen: app) != nil {
            Self.go(to: app)
        } else {
            Self.go(to: web)
        }
    }

    private static func go(to page: URL) {
        #if WALKTHROUGH
        // A trial does not touch the browser of whoever works on this Mac.
        if CommandLine.arguments.contains("--print-pages") { return print("OPEN", page.absoluteString) }
        #endif
        NSWorkspace.shared.open(page)
    }
}
