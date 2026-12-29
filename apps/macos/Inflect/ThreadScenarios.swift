import InflectCore
import SwiftUI

/// Threads for pictures and checks: what the user says goes to the desk, and the answers of the helper are made up here.
extension HelperSample {
    /// A machine that may be read, and written to.
    static func threads(read: Bool = false, write: Bool = true, allowed: Bool = true) -> HelperSample {
        let sample = HelperSample()
        (sample.choice.readThreads, sample.choice.writeThreads, sample.choice.talk) = (read, write, true)
        sample.send(["event": "state", "servers": [["server": server, "name": "Studio Mac", "state": "connected", "writes": allowed]]])
        _ = sample.view()
        _ = sample.desk.outgoing()
        return sample
    }

    private static func name(_ thread: String) -> String { "t3code \(server) \(thread)" }

    static let working: [(thread: String, title: String, state: String, waits: String, minutes: UInt64)] = [
        ("login", "Fix the login page", "working", "nothing", 12),
        ("colors", "Pick the colors of the new charts", "waiting", "answer", 3),
        ("deploy", "Move the invoices to the new API", "waiting", "approval", 26),
        ("notes", "Write the release notes for version 4, with everything customers asked for since the summer", "finished", "nothing", 65),
        ("build", "Check why the nightly build is slow", "failed", "nothing", 130),
        ("tests", "Login tests", "finished", "nothing", 190),
    ]

    /// The number of the last frame for the helper.
    private func asked() -> Int {
        var (bytes, last) = (desk.outgoing(), 0)
        while bytes.count >= 4 {
            let length = bytes.prefix(4).enumerated().reduce(0) { $0 + Int($1.element) << (8 * $1.offset) }
            let frame = try? JSONSerialization.jsonObject(with: Data(bytes.dropFirst(4).prefix(length))) as? [String: Any]
            last = frame?["id"] as? Int ?? last
            bytes = Data(bytes.dropFirst(4 + length))
        }
        return last
    }

    func ask(_ words: String, silent: Bool = false) {
        say(words)
        lists(asked(), silent: silent)
    }

    /// The threads, as the answer to the frame with this number.
    func lists(_ id: Int, silent: Bool = false) {
        send(["event": "threads", "id": id, "silent": silent ? [Self.laptop] : [], "threads": Self.working.map {
            ["id": Self.name($0.thread), "source": "t3_code", "server": Self.server, "thread": $0.thread, "place": "Website", "title": $0.title,
             "state": $0.state, "waits_for": $0.waits, "since": now - $0.minutes * 60_000, "settled": false,
             "link": "https://app.t3.codes/threads/studio/\($0.thread)"] as [String: Any]
        }])
    }

    /// Runs `work` with a home folder that is made up and goes again. The settings of whoever works on this Mac are never
    /// touched, and without that folder there is no picture.
    static func apart<Value>(_ work: (URL) throws -> Value?) -> Value? {
        let home = FileManager.default.temporaryDirectory.appending(path: "onset-apart-\(UUID().uuidString)", directoryHint: .isDirectory)
        let names = ["INFLECT_HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME"]
        let before = names.map { ProcessInfo.processInfo.environment[$0] }
        defer {
            for (name, value) in zip(names, before) { if let value { setenv(name, value, 1) } else { unsetenv(name) } }
            try? FileManager.default.removeItem(at: home)
        }
        setenv(names[0], home.path, 1)
        names.dropFirst().forEach { unsetenv($0) }
        do {
            try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
            return try work(home)
        } catch { return nil }
    }

    static let agentFolders = [".claude", ".codex"]

    /// Claude Code and Codex in a terminal, connected in such a folder.
    static func agents(_ sample: HelperSample, _ sessions: [(agent: String, title: String, state: String, minutes: UInt64, line: String)]) -> HelperSample? {
        apart { home in
            let around = FfiConnectionsAround(support: .ready, calendar: nil, reminders: nil, grok: false, grokAnswers: false, grokBot: false)
            func states() -> [FfiConnectionState] { sample.desk.connections(around: around).filter { ["claude_code", "codex"].contains($0.id) }.map(\.state) }
            _ = sample.desk.lookAtAgents(program: "/usr/bin/true")
            // In an empty folder there is no agent. Anything else is somebody's own.
            guard states() == [.notInstalled, .notInstalled] else { return nil }
            for agent in agentFolders { try FileManager.default.createDirectory(at: home.appending(path: agent), withIntermediateDirectories: false) }
            for agent in ["claude_code", "codex"] { _ = sample.desk.connectAgent(id: agent, program: "/usr/bin/true") }
            sample.send(["event": "sessions", "sessions": sessions.enumerated().map { index, it in
                ["id": "\(it.agent):\(index)", "server": it.agent, "state": it.state, "place": "website", "title": it.title, "line": it.line,
                 "time": sample.now - it.minutes * 60_000, "folder": "/Users/sample/website", "app": "com.apple.Terminal"] as [String: Any]
            }])
            return sample
        }
    }

    /// News of a session, as its hook tells it.
    func session(_ agent: String, _ state: String, _ title: String, _ line: String) {
        send(["event": state, "item": ["id": "\(agent):0", "source": agent, "server": agent, "state": state, "place": "website", "title": title,
                                       "line": line, "time": now, "link": NSNull()]])
    }

    func reads(_ thread: String, _ text: String) {
        send(["event": "read", "id": asked(), "silent": [], "threads": [["id": Self.name(thread), "messages": [["from": "agent", "text": text, "time": now]]]]])
    }

    func wants(options: [String], free: Bool) {
        send(["event": "asks", "id": asked(), "approval": NSNull(), "reached": true, "asks": ["request": "r", "questions": [
            ["id": "q", "text": "Which of these should the lines have? The help page shows the old ones.", "free": free, "many": false, "needed": true,
             "options": options.map { ["label": $0, "value": $0] }],
        ]]])
    }

    func wantsApproval(_ command: String) { send(["event": "asks", "id": asked(), "approval": command, "reached": true, "asks": NSNull()]) }

    var draft: FfiThreadDraft? {
        _ = view()
        return desk.threads(now: now).card?.draft
    }

    /// Send with the text as it is, and what came of it.
    func sends(_ outcome: [String: Any]? = nil) {
        guard let draft else { return }
        guard desk.sendDraft(number: draft.number, text: draft.text, now: now), let outcome else { return }
        send(outcome.merging(["id": asked()]) { $1 })
    }

    /// The card as it stands now. Nil with the engine in Rust, which has no threads.
    func threadPicture() -> BarPicture? {
        guard let alert = view().alert else { return nil }
        return BarPicture(.alert(alert), threads: ThreadExtras(desk.threads(now: now), beside: alert))
    }

    func state() -> HelperState {
        var state = HelperState(view: view())
        var threads = desk.threads(now: now)
        (threads.card, threads.ask) = (nil, nil)
        state.threads = threads
        return state
    }
}

extension SnapshotRenderer {
    /// Everything the app shows when somebody asks about threads, or writes to one.
    static func threadScenes(to folder: URL, _ store: Store) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let client = store.engine as? MockEngineClient, HelperSample.threads().desk.threads(now: 0).writing.isEmpty == false else { return }
        let long = "Tell the login thread to also run the tests, then update the help page so that it says the reset link stays valid for one hour, "
            + "and check the mail that we send with it, because the old one still says a whole day in two places"
        func card(_ words: String, read: Bool = false, write: Bool = true, allowed: Bool = true, silent: Bool = false,
                  _ then: (HelperSample) -> Void = { _ in }) -> BarPicture? {
            let sample = HelperSample.threads(read: read, write: write, allowed: allowed)
            sample.ask(words, silent: silent)
            then(sample)
            return sample.threadPicture()
        }
        let three: [(agent: String, title: String, state: String, minutes: UInt64, line: String)] = [
            ("claude_code", "Clean up the old test data", "waiting", 1, "rm -rf fixtures/old"),
            ("codex", "Translate the help page", "running", 8, ""),
            ("claude_code", "Speed up the image import", "finished", 20, "The import now takes 4 seconds instead of 31."),
        ]
        /// Beside the threads of T3 Code, or alone. `keeps` are those of the sessions that are there.
        func agents(_ words: String, alone: Bool = true, keeps: [Int] = [0, 1, 2]) -> BarPicture? {
            guard let sample = HelperSample.agents(alone ? HelperSample(nil) : .threads(), keeps.map { three[$0] }) else { return nil }
            (sample.choice.talk, sample.choice.writeThreads) = (true, true)
            if alone { sample.say(words) } else { sample.ask(words) }
            return sample.threadPicture()
        }
        func told(_ agent: String, _ state: String, _ title: String, _ line: String) -> BarPicture? {
            guard let sample = HelperSample.agents(HelperSample(nil), [(agent, title, state, 0, line)]) else { return nil }
            sample.session(agent, state, title, line)
            return sample.threadPicture()
        }
        let news = HelperSample.threads()
        news.send(["event": "waiting", "item": ["id": "t3code \(HelperSample.server) colors", "source": "t3_code", "server": HelperSample.server, "state": "waiting",
                                                "place": "Website", "title": "Pick the colors of the new charts", "line": "Which of these should the lines have?",
                                                "time": news.now, "link": "https://app.t3.codes/threads/studio/colors"]])
        let boards: [(String, [BarPicture?])] = [
            ("agents", [
                agents("What are my agents doing?", alone: false), agents("What are my agents doing?"), agents("What is Claude doing?"),
                agents("Is Codex done?"), agents("Is Claude done?", keeps: [2]), agents("Tell the image import session to also log the time"),
            ]),
            ("agent-news", [
                told("claude_code", "waiting", "Clean up the old test data", "rm -rf fixtures/old"),
                told("codex", "waiting", "Translate the help page", "Should the names of the menus stay in English?"),
                told("claude_code", "finished", "Speed up the image import", "The import now takes 4 seconds instead of 31."),
                told("codex", "failed", "Translate the help page", "You have reached your usage limit."),
            ]),
            ("status", [
                card("What are my agents doing?", silent: true), card("What’s running?"), card("Did the login page thread finish?"),
                card("What did the login page thread do?") { $0.reads("login", "The reset link works again. I am running the tests now, 84 of 120 have passed.") },
                card("Did the bicycle thread finish?"), card("Tell the login thread to stop"),
            ]),
            ("send", [
                card("Tell the login page thread to also run the tests"), card(long.replacingOccurrences(of: "login thread", with: "login page thread")),
                card("Tell the colors thread the second one") { $0.wants(options: ["Dark blue", "Red and orange", "The colors of the logo"], free: false) },
                card("Tell the colors thread something calm") { $0.wants(options: ["Dark blue", "Red and orange"], free: true) },
                news.threadPicture(), card("Tell the invoices thread yes") { $0.wantsApproval("npm install stripe") },
            ]),
            ("outcome", [
                card("Tell the login page thread to also run the tests", allowed: false), card("Tell the login page thread to stop", write: false),
                card("Tell the login page thread to stop") { $0.sends(["event": "sent", "how": "steered"]) },
                card("Tell the login page thread to stop") { $0.sends(["event": "not_sent", "why": "unsure"]) },
                card("Tell the login page thread to stop") { $0.sends(["event": "not_sent", "why": "too_little"]) },
                card("Tell the login page thread to stop") { $0.sends() },
            ]),
        ]
        for (name, cards) in boards {
            for notch in [nil, CGSize(width: 200, height: 38)] as [CGSize?] {
                try writePair(to: folder, name: name + (notch == nil ? "" : "-notch"), size: CGSize(width: 1160, height: 760)) {
                    ZStack {
                        Onset.desktop
                        HStack(alignment: .top, spacing: Space.section) {
                            ForEach(0..<2, id: \.self) { column in
                                VStack(spacing: Space.section) {
                                    ForEach(cards.indices.filter { $0 % 2 == column }, id: \.self) { index in
                                        if let bar = cards[index] { if let notch { bar.around(notch).fixedSize() } else { bar.floating } }
                                    }
                                }
                            }
                        }
                    }.onset(store)
                }
            }
        }

        store.section = .buddy
        let before = store.settings
        for (name, write, allowed) in [("off", false, false), ("not-allowed", true, false), ("allowed", true, true)] {
            store.update { ($0.helper.readThreads, $0.helper.writeThreads) = (write, write) }
            client.helper = HelperSample.threads(read: write, write: write, allowed: allowed).state()
            let size = CGSize(width: LayoutSize.window.width, height: 1200)
            try writePair(to: folder, name: "settings-" + name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                ZStack { if wallpaper == nil { Onset.desktop }; Workspace().windowProof(size) }.onset(store).environment(\.appearsActive, true)
            }
        }
        // Agents alone, without T3 Code.
        store.update { ($0.helper.readThreads, $0.helper.writeThreads) = (false, false) }
        if let sample = HelperSample.agents(HelperSample(nil), three) {
            sample.session("claude_code", "waiting", three[0].title, three[0].line)
            var state = sample.state()
            state.connections = sample.desk.connections(around: FfiConnectionsAround(support: .ready, calendar: nil, reminders: nil, grok: false, grokAnswers: false, grokBot: true))
            client.helper = state
            let size = CGSize(width: LayoutSize.window.width, height: 1200)
            try writePair(to: folder, name: "settings-agents", size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                ZStack { if wallpaper == nil { Onset.desktop }; Workspace().windowProof(size) }.onset(store).environment(\.appearsActive, true)
            }
            try writePair(to: folder, name: "menu-agents") {
                ZStack { if wallpaper == nil { Onset.desktop }; MenuPopover(open: { _ in }, setup: {}, demo: {}).windowSurface() }.onset(store).environment(\.appearsActive, true)
            }
        }
        store.update { $0 = before }
        client.helper = HelperState()
    }
}
