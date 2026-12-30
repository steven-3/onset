import AppKit
import InflectCore

/// What the windows show about the helper, the calendar and the reminders. The alert is drawn by the resident process alone.
nonisolated struct HelperState: Codable, Equatable {
    enum Support: String, Codable { case ready, oldSystem, notBuilt }
    var support = Support.ready
    var view = FfiHelperView(machines: [], attempt: nil, notRevoked: false, waiting: [], coming: [], alert: nil, heldBack: false,
                             wakeAt: nil, wantsSomebody: false, readAgain: false, told: nil)
    /// Nil while its switch is off.
    var calendar: AgendaAccess?
    var reminders: AgendaAccess?
    /// The rows of the Buddy page: everything Onset is connected to, or can be.
    var connections: [FfiConnection] = []
    /// There is a file with what was said to Buddy.
    var hasTalks = false
    /// The switches as they are now. Nil where nobody knows them.
    var choice: HelperChoice?
    /// Whether Buddy may write to the threads of each machine, and the threads it can answer. The card is not for the windows.
    var threads: FfiThreadsView?
    /// Other apps that use Buddy: the rows of Claude Code and Codex, and the settings for any other.
    var guests: FfiGuestsView?
}

nonisolated enum HelperRequest: Codable {
    case connect(String), stopConnecting, disconnect(String), open(String)
    /// The user turned one on, or clicked Allow.
    case allow(AgendaKind)
    /// macOS may allow something else by now.
    case look
    /// Claude Code or Codex, by the id of its row.
    case connectAgent(String), disconnectAgent(String)
    /// The same two as apps that use Buddy.
    case connectGuest(String), disconnectGuest(String)
    /// Opens an event or a reminder in its app, or joins the call.
    case openItem(String, joins: Bool)
    /// A click in the settings, the menu or on a card about threads.
    case thread(ThreadRequest)
    /// The web search has another key or none, or a test showed how its key does.
    case searchKey(FfiSearchKey)
    /// The last place of the weather.
    case forgetPlace
    /// The file with what was said to Buddy: in the Finder, or gone.
    case showTalks, clearTalks
}

/// Runs `onset-helper` (docs/HELPER.md) in the resident process, only while a T3 Code is connected or
/// being connected, and reads the calendar and the reminders while they are on. What to show, and when,
/// the engine decides. This gives it the frames, the items, the time and how the screen is.
final class HelperAgent {
    let engine: any EngineClient
    private let pill: RecordingPill
    let desk: FfiHelperDesk
    private let agenda: any AgendaSource
    private let shots: any ScreenshotTaker
    private let apps: any AppSource
    /// Nothing of Onset may be in the picture.
    private var shooting = false
    private var hasGrokBot = false
    /// The questions that came from the field of a card, of which one may still wait for its answer.
    private var typed: Set<String> = []
    /// While a live chat is open: what ends it although nobody touched its card.
    private var chat: [(NotificationCenter, NSObjectProtocol)]?
    /// Of the card that shows them, and gone with it. `looking` is what is fetched now.
    var images: [String: CGImage] = [:]
    var looking: UInt64?
    lazy var places: any PlaceSource = engine.isDemo ? PlaceSample() : MapKitPlaces()
    lazy var mac: any MacSource = engine.isDemo ? MacSample() : ThisMac()
    lazy var files: any FileSource = engine.isDemo ? FileSample() : SpotlightFiles()
    lazy var running: any RunningSource = engine.isDemo ? RunningSample() : RunningApps()
    /// What was listed last. Nothing else of this Mac is opened, hidden or quit for the desk.
    private var (installed, found, runs): (Set<String>, Set<String>, Set<String>) = ([], [], [])
    private var reading: Task<Void, Never>?
    private var readsAgain = false
    /// Which of the two are read now.
    private var read: Set<AgendaKind> = []
    private var asking: Set<AgendaKind> = []
    /// The sound of a timer that is over. A check hears it here.
    var ring: () -> Void = { NSSound(named: "Glass")?.play() }
    /// Nobody can read a card now. A check decides it here, as the Mac that runs it may be locked.
    var isAway: () -> Bool = { HelperAgent.isAway }
    private var timing = false
    /// While a short timer runs, the Mac does not go to sleep by itself, or it would never ring.
    private var awake: NSObjectProtocol?
    /// Only while something waits for somebody to be there.
    private var somebody: Any?
    private let program = Bundle.main.bundleURL.appending(path: "Contents/Helpers/onset-helper")
    private(set) var state = HelperState()
    var onChange: ((HelperState) -> Void)?
    var openMenu: (() -> Void)?
    var openSettings: (() -> Void)?
    var menuOpen = false { didSet { if menuOpen != oldValue { refresh() } } }

    private var searchKey = FfiSearchKey.fine
    /// A check hears here of the page that would open.
    var openPage: @MainActor (URL) -> Void = { HelperAgent.go(to: $0) }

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

    init(engine: any EngineClient, pill: RecordingPill, agenda: any AgendaSource, shots: any ScreenshotTaker, apps: any AppSource) {
        self.engine = engine
        self.pill = pill
        self.agenda = agenda
        self.shots = shots
        self.apps = apps
        desk = FfiHelperDesk(servers: engine.helperServers, told: engine.helperTold)
        desk.restoreTimers(timers: engine.helperTimers)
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
        // Also comes with every new card and with each part of an answer.
        pill.onHeld = { [weak self, desk] in
            desk.held(pinned: $0, words: $1)
            if self?.chat != nil { self?.engine.chatGoesOn() }
        }
        pill.onWritten = { [weak self, desk] in
            desk.draftWritten(number: $0, text: $1)
            if self?.chat != nil { self?.engine.chatGoesOn() }
        }
        pill.onFollowUp = { [weak self] in
            guard let self else { return }
            if chat == nil { typed = [] }
            typed.insert($0)
            desk.typed()
            talked($0)
        }
        pill.onAlertAction = { [weak self] in self?.perform($0) }
        // One change of a calendar comes as several.
        agenda.onChange = { [weak self] in self?.look(after: .milliseconds(500)) }
    }

    func start() {
        lookAtAgents()
        lookAtGuests()
        if desk.isNeeded() { run() }
        look()
        if !read.isEmpty || desk.isNeeded() || !engine.helperTimers.isEmpty { refresh() }
    }

    func stop() {
        restart?.cancel()
        wake?.cancel()
        reading?.cancel()
        listenForSomebody(false)
        agenda.rest()
        read = []
        timing = false
        stayAwake(false)
        end()
        unwatch()
    }

    private func lookForTalks() {
        let has = desk.keptTalks() != nil
        if state.hasTalks != has { state.hasTalks = has }
    }

    func request(_ request: HelperRequest) {
        switch request {
        case .allow(let kind): return allow(kind)
        case .look:
            lookForTalks()
            lookAtAgents()
            lookAtGuests()
            refresh()
            return look()
        case .openItem(let id, let joins): return openItem(id, joins: joins)
        case .thread(let request): return thread(request)
        case .searchKey(let key):
            searchKey = key
            return refresh()
        case .forgetPlace:
            engine.saveWeatherPlace(nil)
            return refresh()
        case .showTalks:
            if let path = desk.keptTalks() { NSWorkspace.shared.activateFileViewerSelecting([URL(filePath: path)]) }
            return
        case .clearTalks:
            try? desk.clearTalks()
            return lookForTalks()
        default: break
        }
        guard state.support == .ready, !engine.isDemo else { return }
        switch request {
        case .allow, .look, .openItem, .thread, .searchKey, .forgetPlace, .showTalks, .clearTalks: break
        case .connectAgent(let id): tell(desk.connectAgent(id: id, program: program.path))
        case .disconnectAgent(let id): tell(desk.disconnectAgent(id: id, program: program.path))
        case .connectGuest(let id): tell(desk.connectGuest(id: id, program: program.path, on: serves, now: Self.now))
        case .disconnectGuest(let id): tell(desk.disconnectGuest(id: id, program: program.path, on: serves, now: Self.now))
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

    static var now: UInt64 { Date.now.ms }

    /// How Claude Code and Codex stand may change without Onset: somebody installs one, or edits its settings.
    private func lookAtAgents() {
        hasGrokBot = URL(string: "grokbot://app").flatMap(NSWorkspace.shared.urlForApplication(toOpen:)) != nil
        guard state.support == .ready, !engine.isDemo else { return }
        tell(desk.lookAtAgents(program: program.path))
    }

    /// Bytes for the helper about the agents. One that starts is told by itself.
    private func tell(_ bytes: Data) {
        if process != nil { send(bytes) } else if desk.isNeeded(), restart == nil { run() }
    }

    // MARK: Other apps that use Buddy

    /// The switch as the desk knows it.
    private var serves = false

    /// The settings of both may change without Onset. A door that is to be open is, and none without the switch.
    private func lookAtGuests() {
        guard state.support == .ready, !engine.isDemo else { return }
        serves = engine.settings.helper.serves
        tell(desk.lookAtGuests(program: program.path, on: serves, now: Self.now))
    }

    /// What they called for. It is on a card, or answered, before this ends.
    private func takeCalls() {
        let calls = desk.takeCalls(choice: engine.settings.helper.record, zone: FfiAgendaZone(days: 400), now: Self.now)
        for reminder in calls {
            Task { [weak self, agenda] in
                // An app is no reason for macOS to ask the user.
                let may = agenda.access(.reminders) == .granted
                let id = may ? await agenda.add(reminder.title, due: reminder.due, wholeDay: reminder.wholeDay, repeats: nil) : nil
                guard let self else { return }
                desk.reminderAdded(reminder, id: id, refused: !may, now: Self.now)
                refresh()
                look()
            }
        }
    }

    // MARK: The calendar and the reminders

    func settingsChanged() {
        let choice = engine.settings.helper
        if choice.serves != serves {
            lookAtGuests()
            // The helper first says to whoever waits that it is over.
            if !serves { Task { [weak self] in
                try? await Task.sleep(for: .seconds(1))
                self?.rest()
            } }
        }
        if !choice.talk { _ = desk.escape() }
        if (choice.calendar, choice.reminders) != (state.calendar != nil, state.reminders != nil) { look() }
        refresh()
    }

    private func access(_ kind: AgendaKind, on: Bool) -> AgendaAccess? {
        !on ? nil : asking.contains(kind) ? .asking : agenda.access(kind)
    }

    /// Reads what is on and allowed, and lets go of everything when nothing is. Reads that are asked
    /// for during one become one more.
    private func look(after pause: Duration = .zero) {
        let choice = engine.settings.helper
        let next = (access(.calendar, on: choice.calendar), access(.reminders, on: choice.reminders))
        if next != (state.calendar, state.reminders) {
            (state.calendar, state.reminders) = next
            onChange?(state)
        }
        let kinds = Set([next.0 == .granted ? AgendaKind.calendar : nil, next.1 == .granted ? .reminders : nil].compactMap(\.self))
        let fewer = !read.isSubset(of: kinds)
        read = kinds
        guard !kinds.isEmpty else {
            reading?.cancel()
            (reading, readsAgain) = (nil, false)
            desk.clearAgenda()
            if asking.isEmpty { agenda.rest() }
            if fewer { refresh() }
            return rest()
        }
        watch()
        guard reading == nil else { return readsAgain = true }
        reading = Task { [weak self] in
            if pause > .zero { try? await Task.sleep(for: pause) }
            guard !Task.isCancelled, let self else { return }
            let zone = FfiAgendaZone()
            let items = await agenda.read(kinds, agendaSpan(zone: zone, now: Self.now))
            guard !Task.isCancelled else { return }
            reading = nil
            desk.setAgenda(events: items.events, reminders: items.reminders, zone: zone, now: Self.now)
            refresh()
            if readsAgain {
                readsAgain = false
                look()
            }
        }
    }

    private func allow(_ kind: AgendaKind) {
        guard agenda.access(kind) == .unasked, asking.insert(kind).inserted else { return look() }
        look()
        Task { [weak self, agenda] in
            await agenda.ask(kind)
            self?.asking.remove(kind)
            self?.look()
        }
    }

    private func openItem(_ id: String, joins: Bool) {
        let link = desk.agendaLink(id: id, joins: joins)
        desk.opened()
        refresh()
        guard let link, let page = agenda.page(link) else { return }
        Self.go(to: page)
    }

    private func finish(_ id: String) {
        desk.reminderDone(id: id)
        Task { [weak self, agenda] in
            if await !agenda.done(id) { self?.engine.observer?(.error(CoreCopy.agendaNotDone)) }
            self?.look()
        }
    }

    /// The first touch of the mouse is enough. macOS asks for no permission to hear of it.
    private func listenForSomebody(_ on: Bool) {
        guard on != (somebody != nil) else { return }
        if let somebody { NSEvent.removeMonitor(somebody) }
        somebody = !on ? nil : NSEvent.addGlobalMonitorForEvents(matching: [.mouseMoved, .leftMouseDown, .scrollWheel]) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.listenForSomebody(false)
                self?.refresh()
            }
        }
    }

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

    /// A check hears here what the helper is told.
    var sent: ((Data) -> Void)?

    private func send(_ bytes: Data) {
        if !bytes.isEmpty { sent?(bytes) }
        // Should the helper be gone, the end of its output says so.
        if !bytes.isEmpty { try? input?.write(contentsOf: bytes) }
    }

    /// Frames of the helper. A check gives them here itself.
    func receive(_ bytes: Data) {
        let orders = desk.receive(bytes: bytes, now: Self.now)
        if orders.calls { takeCalls() }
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
        guard desk.isNeeded() else { return rest() }
        restart = Task { [weak self, ends] in
            try? await Task.sleep(for: .milliseconds(helperRestartPauseMs(ends: ends)))
            guard !Task.isCancelled, let self, desk.isNeeded() else { return }
            run()
        }
    }

    /// Without a machine to follow and an agenda nothing stays: no process, no timer, no observer.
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
            if !agent.read.isEmpty { agent.look() }
        }
        for name in [NSWorkspace.screensDidSleepNotification, NSWorkspace.screensDidWakeNotification,
                     NSWorkspace.sessionDidBecomeActiveNotification, NSWorkspace.sessionDidResignActiveNotification] {
            add(workspace, name) { $0.refresh() }
        }
        for name in ["com.apple.screenIsLocked", "com.apple.screenIsUnlocked"] {
            add(DistributedNotificationCenter.default(), Notification.Name(name)) { $0.refresh() }
        }
        for name in [Notification.Name.NSSystemTimeZoneDidChange, .NSSystemClockDidChange, NSLocale.currentLocaleDidChangeNotification] {
            add(.default, name) { agent in
                TimeZone.ReferenceType.resetSystemTimeZone()
                if !agent.read.isEmpty { agent.look() } else if agent.timing { agent.refresh() }
            }
        }
    }

    private func unwatch() {
        guard read.isEmpty, !timing else { return }
        for (center, observer) in observers { center.removeObserver(observer) }
        observers = []
    }

    /// Asks the engine what is on the screen from now on, and shows it.
    func refresh(question: String = "") {
        let now = Self.now
        let away = isAway()
        let watched = !away && Self.isWatched
        let choice = engine.settings.helper, barFree = !pill.busy && !shooting
        let screen = FfiHelperScreen(free: barFree && !away && !watched, barFree: barFree, away: away, menuOpen: menuOpen, idleMs: Self.idle)
        var view = desk.view(choice: choice.record, screen: screen, now: now)
        if let told = view.told { engine.saveHelperTold(told) }
        listenForSomebody(view.wantsSomebody)
        send(desk.outgoing())
        var threads = desk.threads(now: now)
        if let ask = threads.ask { answer(ask) }
        if let place = threads.weatherPlace.take() { engine.saveWeatherPlace(place) }
        // What was only said has no field to go back to.
        if !typed.contains(threads.again) { threads.again = "" }
        pill.tell(view.alert, question: question, threads: ThreadExtras(threads, beside: view.alert, images: images(for: threads.show, barFree: barFree)))
        keepTime(desk.timers(sounds: engine.settings.sounds, now: now))
        let again = view.heldBack && watched ? now + Self.watchedAgain : nil
        wake?.cancel()
        wake = [view.wakeAt, again].compactMap(\.self).min().map { time in
            let pause = Duration.milliseconds(Int64(time) - Int64(now))
            return Task { [weak self] in
                // Also counts while the Mac sleeps. A second more or less lets macOS wake up once for several.
                try? await Task.sleep(for: pause, tolerance: pause > .seconds(60) ? .seconds(1) : nil, clock: .continuous)
                if !Task.isCancelled { self?.refresh() }
            }
        }
        // The rest is not for the windows, and would only wake them.
        let readsAgain = view.readAgain, briefs = threads.brief
        threads.brief = false
        (view.alert, view.heldBack, view.wakeAt, view.wantsSomebody, view.readAgain, view.told) = (nil, false, nil, false, false, nil)
        (threads.card, threads.ask, threads.again, threads.sources, threads.show) = (nil, nil, "", [], nil)
        let connections = desk.connections(around: around), guests = desk.guests(around: around)
        if view != state.view || choice != state.choice || connections != state.connections || threads != state.threads || guests != state.guests {
            (state.view, state.choice, state.connections, state.threads, state.guests) = (view, choice, connections, threads, guests)
            onChange?(state)
        }
        if readsAgain { look() }
        if briefs { carry(out: desk.brief(zone: FfiAgendaZone(days: 400), now: now), words: "") }
        if let words = desk.nextWords(now: now) { carryOut(words) }
    }

    private func keepTime(_ timers: FfiTimersView) {
        if let save = timers.save { engine.saveHelperTimers(save) }
        if timers.rings { ring() }
        stayAwake(timers.keepsAwake)
        guard timing != timers.isRunning else { return }
        timing = timers.isRunning
        // Also hears of the end of sleep and of a clock that is set.
        if timing { watch() } else { rest() }
    }

    private func stayAwake(_ on: Bool) {
        guard on != (awake != nil) else { return }
        if let awake { ProcessInfo.processInfo.endActivity(awake) }
        awake = on ? ProcessInfo.processInfo.beginActivity(options: .idleSystemSleepDisabled, reason: "A timer runs") : nil
    }

    private var around: FfiConnectionsAround {
        let settings = engine.settings
        return FfiConnectionsAround(support: state.support.record, calendar: state.calendar?.record, reminders: state.reminders?.record,
                                    grok: settings.providers.contains { $0.id == .grok }, grokAnswers: settings.helper.answers == .grok,
                                    grokBot: hasGrokBot, search: settings.helper.webSearch == nil ? nil : searchKey)
    }

    /// Since somebody last used the keyboard or the mouse.
    private static var idle: UInt64 {
        #if WALKTHROUGH
        if CommandLine.arguments.contains("--alerts-while-locked") { return 0 }
        #endif
        // Any kind of event.
        guard let any = CGEventType(rawValue: ~0) else { return 0 }
        return UInt64(max(0, CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: any) * 1000))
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

    static var canGlance: Bool {
        Buddy.Menu.permitsGlance(away: isAway, idle: idle, lowPower: ProcessInfo.processInfo.isLowPowerModeEnabled,
                                  reduced: NSWorkspace.shared.accessibilityDisplayShouldReduceMotion)
    }

    /// Somebody records or shares the screen. macOS has no documented question for that. This one is
    /// as old as screen sharing, and without it alerts simply come.
    private static let isWatchedNow: (@convention(c) () -> Bool)? = {
        guard let address = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGSIsScreenWatcherPresent") else { return nil }
        return unsafeBitCast(address, to: (@convention(c) () -> Bool).self)
    }()
    private static var isWatched: Bool { isWatchedNow?() ?? false }

    // MARK: What the user says

    /// What the resident process hears of the talk shortcut.
    func receive(_ event: EngineEvent) {
        switch event {
        // Comes before the bar shows the recording, which takes the place of the card.
        case .talkStarted: desk.talkStarted(now: Self.now)
        case .talk(let words): talked(words)
        // Before the status says that something is recorded.
        case .chatStarted: beginChat()
        case .chatEnded(let answersTheRest): chatIsOver(answersTheRest: answersTheRest)
        case .escape: if desk.escape() { refresh() }
        default: break
        }
    }

    /// The microphone is on, and this card says so until it is off.
    private func beginChat() {
        guard chat == nil else { return }
        let workspace = NSWorkspace.shared.notificationCenter
        var ends = [NSWorkspace.willSleepNotification, NSWorkspace.screensDidSleepNotification, NSWorkspace.sessionDidResignActiveNotification]
            .map { (workspace, $0) }
        ends.append((DistributedNotificationCenter.default(), Notification.Name("com.apple.screenIsLocked")))
        chat = ends.map { center, name in
            (center, center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in MainActor.assumeIsolated { self?.giveUpChat() } })
        }
        pill.chatting = true
        desk.chatStarted(shortcut: engine.settings.helper.talkShortcut.display)
        refresh()
    }

    /// The close button, and a Mac that sleeps or is locked.
    private func giveUpChat() {
        guard chat != nil else { return }
        do { try engine.cancelDictation() } catch { engine.observer?(.error(error.userMessage)) }
        chatIsOver(answersTheRest: false)
    }

    private func chatIsOver(answersTheRest: Bool) {
        guard let ends = chat else { return }
        for (center, observer) in ends { center.removeObserver(observer) }
        chat = nil
        pill.chatting = false
        desk.chatEnded(answersTheRest: answersTheRest, now: Self.now)
        refresh()
    }

    private func talked(_ words: String) {
        guard engine.settings.helper.talk else { return }
        // In a chat words can come while Buddy still answers. `refresh` gets them back when it is their turn.
        if desk.chatWaits(words: words) { refresh() } else { carryOut(words) }
    }

    private func carryOut(_ words: String) {
        let settings = engine.settings
        let service = settings.providers.first { $0.id == settings.helper.answers && $0.isAService }?.name
        // A reminder can be for a day of next year, and a dictation was made on one of the last.
        carry(out: desk.talked(words: words, choice: settings.helper.record, service: service, zone: FfiAgendaZone(past: 400, days: 400), now: Self.now), words: words)
    }

    private func carry(out order: FfiTalkOrder, words: String) {
        switch order {
        case .nothing: break
        case .open(let id): open(id)
        case .unmake(let id): unmake(id)
        case .addEvent(let title, let start, let end, let wholeDay): addEvent(title, start: start, end: end, wholeDay: wholeDay)
        case .removeEvent(let id): removeEvent(id)
        case .findApp: findApp(words)
        case .handOver(let address, let question):
            guard let page = URL(string: address), page.scheme == "https" else { break }
            if !question.isEmpty { _ = copyText(question) }
            openPage(page)
        case .openPage(let address):
            guard let page = URL(string: address), page.scheme == "https", page.host() != nil else { break }
            openPage(page)
        case .openApp(let path):
            guard installed.contains(path) else { return did(.appFailed) }
            Task { [weak self, apps] in self?.did(await apps.open(path) ? .appOpened : .appFailed) }
        case .findFiles(let search): findFiles(search, words)
        case .openFile(let path, let shows):
            guard found.contains(path) else { return did(.fileWent(.failed)) }
            Task { [weak self, files] in self?.did(.fileWent(await files.open(path, shows: shows))) }
        case .openFolder(let folder): Task { [weak self, files] in self?.did(.fileWent(await files.open(folder))) }
        case .findRunning: findRunning(words)
        case .handle(let does, let paths):
            guard !paths.isEmpty, runs.isSuperset(of: paths) else { return did(.handled(.failed)) }
            Task { [weak self, running] in self?.did(.handled(await running.handle(does, paths))) }
        case .openPane(let page): Task { [weak self, running] in self?.did(.paneOpened(await running.openPane(page))) }
        case .sleepDisplay: Task { [weak self, running] in self?.did(.displaySlept(await running.sleepDisplay())) }
        case .shot(let of, let copies): shoot(of, copies: copies)
        case .remind(let title, let due, let wholeDay, let repeats): remind(title, due: due, wholeDay: wholeDay, repeats: repeats)
        case .findReminders(let asks): findReminders(asks: asks, words)
        case .changeReminder(let id, let to): changeReminder(id, to: to)
        case .ask(let id, let system, let user, let search, let window):
            answer(FfiThreadQuestion(id: id, system: system, user: user, search: search, window: window))
        case .turn(let turn):
            Task { [weak self, mac] in
                let (before, now) = await mac.turn(turn)
                self?.did(.turned(before: before, now: now))
            }
        case .play(let play): Task { [weak self, mac] in self?.did(.played(await mac.play(play))) }
        case .playSong(let song): playSong(song, words)
        case .arrange(let to, let app, let waits): Task { [weak self, mac] in self?.did(.arranged(await mac.arrange(to, of: app, waits: waits))) }
        case .look(let id, let of): look(id, of: of)
        case .readSelection: readSelection(words)
        // Only a click gives it, see `replaceSelection`.
        case .replace: break
        }
        refresh(question: words)
    }

    private func answer(_ ask: FfiThreadQuestion) {
        Task { [weak self, engine, desk] in
            // Ends when the desk does not wait for it any more: Escape, the close button, another card.
            let done = await engine.answer(ask, desk: desk, offer: { offer in
                if let self, self.desk.toolAsks(id: ask.id, offer: offer, now: Self.now) { self.refresh() }
            }) { text in
                if let self, self.desk.talkPart(id: ask.id, text: text) { self.refresh() }
            }
            self?.did(done)
        }
    }

    func did(_ done: FfiTalkDone) {
        if case .answered(_, _, _, let searched, _) = done {
            switch searched {
            case .found: searchKey = .fine
            case .badKey: searchKey = .refused
            case .noCredit: searchKey = .noCredit
            case .no, .failed, .itself, .tool: break
            }
        }
        desk.talkDone(done: done, now: Self.now)
        refresh()
        logTrouble()
    }

    private func logTrouble() { if let reason = desk.takeTrouble() { engine.logBuddy(reason) } }

    /// Spotify needs the link of the song, and the desk gets it from the service that answers.
    private func playSong(_ song: FfiSong, _ words: String) {
        Task { [weak self, mac] in
            let played = await mac.play(song)
            guard let self else { return }
            if let played { did(.played(played)) } else { carry(out: desk.findTrack(now: Self.now), words: words) }
        }
    }

    private func shoot(_ of: FfiShotOf, copies: Bool) {
        guard !shooting else { return }
        shooting = true
        Task { [weak self, pill, shots] in
            // The bar is on its way out, and the window server has to have drawn the screen without it.
            for _ in 0..<100 where !pill.isGone { try? await Task.sleep(for: .milliseconds(20)) }
            try? await Task.sleep(for: .milliseconds(50))
            let done = await shots.take(of, copies: copies)
            self?.shooting = false
            self?.did(done)
        }
    }

    /// macOS asks at the first reminder, and not before.
    private func mayUseReminders() async -> Bool {
        if agenda.access(.reminders) == .unasked {
            asking.insert(.reminders)
            await agenda.ask(.reminders)
            asking.remove(.reminders)
        }
        return agenda.access(.reminders) == .granted
    }

    private func remind(_ title: String, due: UInt64, wholeDay: Bool, repeats: FfiRepeat?) {
        Task { [weak self, agenda] in
            guard await self?.mayUseReminders() == true else {
                self?.did(.remindersRefused)
                return
            }
            let id = await agenda.add(title, due: due, wholeDay: wholeDay, repeats: repeats)
            self?.did(id.map { .reminded(id: $0) } ?? .reminderFailed)
            self?.look()
        }
    }

    private func unmake(_ id: String) {
        Task { [weak self, agenda] in
            self?.did(.unmade(removed: await agenda.remove(id)))
            self?.look()
        }
    }

    private func readSelection(_ words: String) {
        Task { [weak self, engine] in
            let found = await engine.selection()
            guard let self else { return }
            carry(out: desk.takeSelection(found: found, now: Self.now), words: words)
        }
    }

    /// The user clicked the button for it. The engine looks once more at what is selected.
    private func replaceSelection() {
        guard case .replace(let place, let old, let text) = desk.replace() else { return }
        // The words go to the app behind the card, which needs the keyboard for them.
        pill.letGoOfKeyboard()
        Task { [weak self, engine] in self?.did(.replaced(how: await engine.replaceSelection(place: place, old: old, text: text))) }
    }

    /// Without `asks` the words may be about something else, and macOS is not asked for them.
    private func findReminders(asks: Bool, _ words: String) {
        Task { [weak self, agenda] in
            if asks, await self?.mayUseReminders() != true {
                self?.did(.remindersRefused)
                return
            }
            let all = agenda.access(.reminders) == .granted ? await agenda.open() : []
            guard let self else { return }
            carry(out: desk.pickReminder(reminders: all, now: Self.now), words: words)
        }
    }

    private func changeReminder(_ id: String, to: FfiReminderTo) {
        Task { [weak self, agenda] in
            self?.did(.reminderChanged(changed: await agenda.change(id, to: to)))
            self?.look()
        }
    }

    private func findApp(_ words: String) {
        Task { [weak self, apps] in
            let all = await apps.installed()
            guard let self else { return }
            installed = Set(all.map(\.path))
            carry(out: desk.pickApp(apps: all, now: Self.now), words: words)
        }
    }

    private func findFiles(_ search: FfiFileSearch, _ words: String) {
        Task { [weak self, files] in
            let all = await files.find(search)
            guard let self else { return }
            found = Set(all.map(\.path))
            carry(out: desk.pickFile(files: all, now: Self.now), words: words)
        }
    }

    private func findRunning(_ words: String) {
        let all = running.all()
        runs = Set(all.map(\.path))
        carry(out: desk.pickRunning(apps: all, now: Self.now), words: words)
    }

    /// Asks macOS for nothing: the calendar is on, or the desk would not have asked, and its row on the Buddy page has Allow.
    private func addEvent(_ title: String, start: UInt64, end: UInt64, wholeDay: Bool) {
        Task { [weak self, agenda] in
            guard agenda.access(.calendar) == .granted else {
                self?.did(.eventRefused)
                return
            }
            let id = await agenda.addEvent(title, start: start, end: end, wholeDay: wholeDay)
            self?.did(id.map { .eventAdded(id: $0) } ?? .eventFailed)
            self?.look()
        }
    }

    private func removeEvent(_ id: String) {
        Task { [weak self, agenda] in
            self?.did(.eventRemoved(removed: await agenda.removeEvent(id)))
            self?.look()
        }
    }

    private func allow(in pane: String) {
        desk.opened()
        if let page = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_" + pane) { Self.go(to: page) }
    }

    // MARK: What the user does

    private func perform(_ action: PillView.Action) {
        switch action {
        case .step(let step):
            switch step {
            case .open(let id): open(id)
            case .join(let id): return openItem(id, joins: true)
            case .event(let id): return openItem(id, joins: false)
            case .done(let id): finish(id)
            case .undo: if let setting = desk.undoStop() { engine.turn(setting, on: true) }
            case .show:
                desk.opened()
                openMenu?()
            case .unmake(let id): return unmake(id)
            case .unmakeEvent(let id): return removeEvent(id)
            case .stopTimer(let id): desk.stopTimer(id: id, now: Self.now)
            case .copy(let text):
                // The card of a chat stays.
                if chat != nil {
                    if copyText(text) { pill.copiedFromChat() }
                    return
                }
                desk.opened()
                if copyText(text) { return pill.copied() }
            case .reveal(let path):
                desk.opened()
                Task { [files] in _ = await files.open(path, shows: true) }
            case .settings:
                desk.opened()
                openSettings?()
            case .allowReminders: allow(in: "Reminders")
            case .allowScreen: allow(in: "ScreenCapture")
            case .allowAutomation: allow(in: "Automation")
            case .seeWindow(let words):
                engine.turn("helper.read_window", on: true)
                return talked(words)
            // The desk knows whether this card still counts, and the engine what was shown on it.
            case .useTool(let number): if desk.allowTool(number: number, now: Self.now) { engine.allowTool(number) }
            case .replace: return replaceSelection()
            case .openPage(let address):
                desk.opened()
                if let page = URL(string: address), page.scheme == "https", page.host() != nil { openPage(page) }
            case .takeBack(let id): return carry(out: desk.takeBack(id: id), words: "")
            case .nothing: break
            }
        case .dismiss:
            giveUpChat()
            desk.dismissed(now: Self.now)
        case .thread(let request): return thread(request)
        // The card stays: one answer has several pages. Nothing but a page of the web is opened, whatever it says.
        case .source(let address):
            if let page = URL(string: address), page.scheme == "https" { Self.go(to: page) }
            return
        case .pickReminder(let id): return carry(out: desk.pick(id: id, now: Self.now), words: "")
        case .pickFile(let id, let shows): return carry(out: desk.pickRow(id: id, shows: shows), words: "")
        case .later: desk.later(now: Self.now)
        case .stopKind: if let setting = desk.stopKind(now: Self.now) { engine.turn(setting, on: false) }
        default: return
        }
        refresh()
    }

    private func open(_ id: String) {
        let link = desk.link(id: id)
        let place = desk.place(id: id)
        if pill.shows(id) { desk.opened() }
        if let place { return Self.go(to: place) }
        guard let link, let web = URL(string: link.web) else { return }
        // The app of T3 Code where there is one, else the browser.
        if let app = URL(string: link.app), NSWorkspace.shared.urlForApplication(toOpen: app) != nil {
            Self.go(to: app)
        } else {
            Self.go(to: web)
        }
    }

    /// Brings the terminal of a session to the front, or shows its folder in the Finder. The folder is never opened.
    private static func go(to place: FfiAgentPlace) {
        #if WALKTHROUGH
        if CommandLine.arguments.contains("--print-pages") { return print("OPEN", place.app, place.folder) }
        #endif
        if !place.app.isEmpty, let app = NSRunningApplication.runningApplications(withBundleIdentifier: place.app).first?.bundleURL {
            // `activate` of the app itself does nothing while Onset is not in front.
            return NSWorkspace.shared.openApplication(at: app, configuration: .init())
        }
        NSWorkspace.shared.activateFileViewerSelecting([URL(filePath: place.folder)])
    }

    private static func go(to page: URL) {
        #if WALKTHROUGH
        // A trial does not touch the browser of whoever works on this Mac.
        if CommandLine.arguments.contains("--print-pages") { return print("OPEN", page.absoluteString) }
        #endif
        // Its links are pages for the browser and places for its app.
        if page.host() == "maps.apple.com", let maps = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.Maps") {
            NSWorkspace.shared.open([page], withApplicationAt: maps, configuration: NSWorkspace.OpenConfiguration())
            return
        }
        NSWorkspace.shared.open(page)
    }
}
