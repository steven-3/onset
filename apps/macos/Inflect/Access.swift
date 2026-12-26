import InflectCore

/// What macOS allows Onset and the status that follows from it, from one read.
nonisolated struct Access: Codable, Equatable {
    var permissions: [PermissionKind: PermissionState]
    var status: EngineStatus
    /// Nil when they could not be listed. `problem` says why.
    var microphones: [AudioDevice]?
    var problem: String?

    /// Whether the shortcut can hear its keys.
    var hearsKeys: Bool { permissions[.accessibility] == .granted || permissions[.inputMonitoring] == .granted }
}

/// Reads the access in the process that has the engine. macOS takes about 10 ms a permission, so
/// the main thread never waits for it, and refreshes asked for during a read share the next one.
final class AccessReader {
    /// What the last read said. Nil until the first one ends.
    private(set) var permissions: [PermissionKind: PermissionState]?
    private let read: () async throws -> Access
    private let done: (Int, Access) -> Void
    /// The number of the newest refresh the window process asked for.
    private var number = 0
    private var wanted = false
    private var reading = false
    private var changes = 0

    init(read: @escaping () async throws -> Access, done: @escaping (Int, Access) -> Void) {
        self.read = read
        self.done = done
    }

    /// The engine told a new status itself. A read under way may have an older one.
    func statusChanged(_ status: EngineStatus) {
        changes += 1
        if case .needsPermission(let kind) = status, permissions?[kind] == .granted { refresh() }
    }

    /// `number` goes back to `done` with the answer, so that whoever asked can tell a late one.
    func refresh(_ number: Int? = nil) {
        if let number { self.number = number }
        wanted = true
        guard !reading else { return }
        reading = true
        Task {
            defer { reading = false }
            while wanted {
                wanted = false
                let seen = changes
                // Without an answer what was known stays.
                guard let access = try? await read() else { continue }
                wanted = wanted || seen != changes
                if wanted { continue }
                permissions = access.permissions
                done(self.number, access)
            }
        }
    }
}
