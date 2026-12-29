#if BEHAVIOR
import AppKit
import InflectCore
import SwiftUI

/// The menu bar popover never waits for macOS to tell a permission, and what comes later is right.
/// Shows no window and asks macOS for nothing: the permissions are made up here.
enum AccessCheck {
    private nonisolated static let granted: [PermissionKind: PermissionState] =
        [.microphone: .granted, .accessibility: .granted, .inputMonitoring: .granted]
    private nonisolated static let revoked: [PermissionKind: PermissionState] =
        [.microphone: .denied, .accessibility: .granted, .inputMonitoring: .granted]

    static func run() async throws {
        try await checkReader()
        try await checkShortcut()
        try await checkPopover()
    }

    /// A read that ends when the check says so, like one on a slow Mac.
    private final class Read {
        private(set) var begun = 0
        private var waiting: [CheckedContinuation<Access, Error>] = []
        func callAsFunction() async throws -> Access {
            begun += 1
            return try await withCheckedThrowingContinuation { waiting.append($0) }
        }
        func end(_ access: Access) async throws {
            try await until { !self.waiting.isEmpty }
            waiting.removeFirst().resume(returning: access)
            try await settle()
        }
        func fail() async throws {
            try await until { !self.waiting.isEmpty }
            waiting.removeFirst().resume(throwing: CocoaError(.userCancelled))
            try await settle()
        }
    }

    private static func until(_ condition: () -> Bool) async throws {
        for _ in 0..<500 where !condition() { try await Task.sleep(for: .milliseconds(10)) }
        precondition(condition(), "Nothing happened for five seconds")
    }
    private static func settle() async throws { try await Task.sleep(for: .milliseconds(30)) }

    private static func checkReader() async throws {
        let read = Read()
        var answers: [(number: Int, access: Access)] = []
        let reader = AccessReader(read: { try await read() }, done: { answers.append(($0, $1)) })
        let all = Access(permissions: granted, status: .ready)
        let none = Access(permissions: revoked, status: .needsPermission(.microphone))

        reader.refresh()
        try await read.end(all)
        precondition(answers.count == 1 && reader.permissions == granted)

        // Many quick clicks: one read more, whose answer is the only one.
        reader.refresh(1)
        try await until { read.begun == 2 }
        for number in 2...20 { reader.refresh(number) }
        try await read.end(all)
        precondition(answers.count == 1, "An older refresh answered for a newer one")
        try await read.end(none)
        precondition(answers.count == 2 && answers[1] == (20, none) && read.begun == 3 && reader.permissions == revoked)

        // A dictation starts during a read: its older status is not told.
        reader.refresh(21)
        try await until { read.begun == 4 }
        reader.statusChanged(.recording(.hold))
        try await read.end(all)
        precondition(answers.count == 2, "A read from before the dictation hid it")
        try await read.end(Access(permissions: granted, status: .recording(.hold)))
        precondition(answers.count == 3 && answers[2].access.status == .recording(.hold))

        // The engine gives no answer: what was known stays, and the next refresh works.
        reader.refresh(22)
        try await read.fail()
        precondition(answers.count == 3 && reader.permissions == granted)
        reader.refresh(23)
        try await read.end(all)
        precondition(answers.count == 4 && answers[3].number == 23)

        // The engine misses a permission that was there at the last read: the advice needs a new one.
        reader.statusChanged(.needsPermission(.microphone))
        try await read.end(none)
        precondition(answers.count == 5 && reader.permissions == revoked)
        reader.statusChanged(.needsPermission(.microphone))
        try await settle()
        precondition(read.begun == 8, "\(read.begun)")
        print("PASS one read at a time, and only the newest answer counts")
    }

    /// The agent, without its menu bar item, on an engine that takes its time.
    private final class Received {
        var messages: [PanelMessage] = []
        var reads: Int { messages.count { if case .event(.accessRead(1, _)) = $0 { true } else { false } } }
        var session: PanelSession? {
            messages.lazy.compactMap {
                if case .result(_, let data) = $0 { try? JSONDecoder().decode(PanelSession.self, from: data) } else { nil }
            }.first
        }
    }
    private static func checkShortcut() async throws {
        nonisolated enum Moment: CaseIterable { case usual, recorderOpen, paused, quit }
        for moment in Moment.allCases {
            let read = Read()
            let engine = MockEngineClient(isDemo: false)
            engine.slowRead = { try await read() }
            let agent = StatusAgent(engine: engine, setup: false)
            let pipe = Pipe()
            let writer = PipeWriter(pipe.fileHandleForWriting)
            let received = Received()
            let reading = Task {
                for try await line in pipe.fileHandleForReading.bytes.lines {
                    received.messages.append(try JSONDecoder().decode(PanelMessage.self, from: Data(line.utf8)))
                }
            }
            agent.writer = writer
            func ask(_ operation: EngineOperation) { agent.respond(to: PanelRequest(id: UUID(), operation: operation), writer: writer) }
            ask(.refreshAccess(1))
            try await until { read.begun == 1 }
            switch moment {
            case .usual: break
            case .recorderOpen: ask(.setShortcutSuspended(true))
            case .paused: ask(.setPaused(true))
            case .quit: agent.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification))
            }
            // The agent answers while the engine still asks macOS.
            ask(.session)
            try await until { received.session != nil }
            precondition(engine.armed == 0)
            try await read.end(Access(permissions: granted, status: .ready))
            if moment != .quit { try await until { received.reads == 1 } }
            if moment == .usual { try await until { engine.armed == 1 } }
            precondition(engine.armed == (moment == .usual ? 1 : 0), "\(moment): the shortcut was turned on \(engine.armed) times")

            writer.close()
            try await reading.value
            precondition(received.reads == (moment == .quit ? 0 : 1), "\(moment): \(received.messages)")
            let session = received.session!
            precondition(session.permissions == nil && session.status == nil && session.paused == (moment == .paused))
        }
        print("PASS a late refresh turns the shortcut on, but not under an open sheet, on pause or on quit")
    }

    /// The window process, with this check in place of the agent.
    private static func checkPopover() async throws {
        let requests = Pipe(), messages = Pipe()
        fflush(stdout)
        let output = dup(STDOUT_FILENO)
        dup2(requests.fileHandleForWriting.fileDescriptor, STDOUT_FILENO)
        let client = PanelClient(demo: false)
        dup2(output, STDOUT_FILENO)
        close(output)
        dup2(messages.fileHandleForReading.fileDescriptor, STDIN_FILENO)
        client.connection.listen { [weak client] message in if case .event(let event) = message { client?.observer?(event) } }
        let writer = PipeWriter(messages.fileHandleForWriting)

        let agent = Agent(engine: MockEngineClient(), writer: writer)
        try agent.listen(to: requests.fileHandleForReading)
        func frame(_ store: Store) {
            let host = NSHostingView(rootView: MenuPopover(open: { _ in }, setup: {}, demo: {}).onset(store))
            host.frame.size = host.fittingSize
            host.layoutSubtreeIfNeeded()
            precondition(host.frame.height > 200)
        }
        func opened(_ session: PanelSession) -> Store {
            _ = agent.taken()
            let store = Store(client, session: session)
            frame(store)
            let asked = agent.taken()
            precondition(!asked.isEmpty && asked.allSatisfy { !["status", "check", "refreshAccess"].contains($0) },
                         "The first frame waited for macOS: \(asked)")
            return store
        }

        // Before the agent's first read has ended nothing is known, and nothing is claimed to be missing.
        let unknown = opened(PanelSession())
        precondition(unknown.dictationBlocker == nil && unknown.error == nil && !unknown.microphones.isEmpty)
        // What was known to be missing shows from the first frame.
        let missing = opened(PanelSession(permissions: revoked, status: .needsPermission(.microphone)))
        precondition(missing.dictationBlocker?.contains("System Settings") == true)
        precondition(opened(PanelSession(paused: true, permissions: granted, status: .ready)).paused)

        // Open and closed many times, with no answer: every frame comes, and each open asks once.
        let store = opened(PanelSession(permissions: granted, status: .ready))
        for _ in 0..<20 { store.refreshPermissions(); frame(store) }
        try await until { agent.count == 20 }
        let asked = agent.taken()
        precondition(asked == Array(repeating: "refreshAccess", count: 20), "\(asked)")

        func tell(_ number: Int, _ permissions: [PermissionKind: PermissionState]) async throws {
            let status: EngineStatus = permissions[.microphone] == .granted ? .ready : .needsPermission(.microphone)
            writer.send(PanelMessage.event(.accessRead(number, Access(permissions: permissions, status: status))))
            try await settle()
        }
        // Turned off in System Settings, seen while the popover is open, then turned on again.
        try await tell(20, revoked)
        precondition(store.status == .needsPermission(.microphone) && store.permissions == revoked)
        frame(store)
        store.refreshPermissions()
        try await tell(21, granted)
        precondition(store.ready && store.permissions == granted)
        try await tell(19, revoked)
        precondition(store.ready && store.permissions == granted, "An older refresh took the place of a newer one")

        // The user allows the microphone. A refresh from before that has an older answer.
        store.refreshPermissions()
        try await tell(22, [.accessibility: .granted])
        precondition(store.permissions[.microphone] == nil)
        store.refreshPermissions()
        await store.request(.microphone)
        precondition(store.permissions[.microphone] == .granted)
        try await tell(23, revoked)
        precondition(store.permissions[.microphone] == .granted, "A refresh undid what the user had just allowed")
        try await tell(24, granted)
        precondition(store.ready && store.error == nil)
        print("PASS the popover shows at once with what was known, and then what is so")
    }

    /// Answers the window process from another thread, since that process waits on its main thread.
    /// It never answers a refresh, as an engine that is slow or gone.
    private nonisolated final class Agent: @unchecked Sendable {
        private let lock = NSLock()
        private var asked: [String] = []
        private let answers: [String: Data]
        private let writer: PipeWriter

        @MainActor init(engine: MockEngineClient, writer: PipeWriter) {
            self.writer = writer
            let encoder = JSONEncoder()
            answers = [
                "settings": try! encoder.encode(engine.settings), "vocabulary": try! encoder.encode(engine.vocabulary),
                "history": try! encoder.encode(engine.entries), "microphones": try! encoder.encode(engine.microphones),
                "models": try! encoder.encode(ModelInventory(catalog: engine.catalog, installed: engine.installed, diskBytes: 0)),
                "buildInfo": try! encoder.encode(engine.buildInfo), "updateState": try! encoder.encode(engine.updateState),
                "helper": try! encoder.encode(engine.helper), "tools": try! encoder.encode(engine.tools),
                "request": try! encoder.encode(PermissionState.granted),
                "status": try! encoder.encode(EngineStatus.ready), "check": try! encoder.encode(PermissionState.granted),
            ]
        }
        var count: Int { lock.withLock { asked.count } }
        func taken() -> [String] { lock.withLock { defer { asked = [] }; return asked } }

        func listen(to file: FileHandle) throws {
            DispatchQueue.global(qos: .userInitiated).async { [self] in
                var buffer = Data()
                while true {
                    let data = file.availableData
                    if data.isEmpty { return }
                    buffer.append(data)
                    while let end = buffer.firstIndex(of: 10) {
                        let request = try! JSONDecoder().decode(PanelRequest.self, from: buffer[..<end])
                        buffer = Data(buffer[(end + 1)...])
                        let name = String("\(request.operation)".prefix { $0 != "(" })
                        lock.withLock { asked.append(name) }
                        if let answer = answers[name] { writer.send(PanelMessage.result(request.id, answer)) }
                    }
                }
            }
        }
    }
}
#endif
