import Foundation
import InflectCore

#if !ONSET_BLOOD
// Private pipes connect two instances of this exact executable. Reuse the generated
// binary codecs so no second description of a UniFFI record can drift from Rust.
// The records of the Blood engine are Codable themselves.
private nonisolated protocol BindingRecord {
    static var readValue: (inout (data: Data, offset: Int)) throws -> Self { get }
    static var writeValue: (Self, inout [UInt8]) -> Void { get }
}

extension BindingRecord {
    public init(from decoder: Decoder) throws {
        var cursor = (data: try Data(from: decoder), offset: 0)
        self = try Self.readValue(&cursor)
    }

    public func encode(to encoder: Encoder) throws {
        var bytes = [UInt8]()
        Self.writeValue(self, &bytes)
        try Data(bytes).encode(to: encoder)
    }
}

extension FfiActivation: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiActivation.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiActivation.write }
}

extension FfiAppStyles: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiAppStyles.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiAppStyles.write }
}

extension FfiHelperView: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiHelperView.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiHelperView.write }
}

extension FfiAppliedStyle: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiAppliedStyle.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiAppliedStyle.write }
}

extension FfiAudioDevice: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiAudioDevice.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiAudioDevice.write }
}

extension FfiAudioLevel: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiAudioLevel.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiAudioLevel.write }
}

extension FfiChatGptStatus: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiChatGptStatus.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiChatGptStatus.write }
}

extension FfiConnection: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiConnection.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiConnection.write }
}

extension FfiConnectionVerdict: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiConnectionVerdict.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiConnectionVerdict.write }
}

extension FfiDownloadPhase: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiDownloadPhase.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiDownloadPhase.write }
}

extension FfiHotkeyBinding: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiHotkeyBinding.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiHotkeyBinding.write }
}

extension FfiHuggingFaceCandidate: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiHuggingFaceCandidate.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiHuggingFaceCandidate.write }
}

extension FfiModeKind: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiModeKind.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiModeKind.write }
}

extension FfiModelBenchmarks: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiModelBenchmarks.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiModelBenchmarks.write }
}

extension FfiModelCapabilities: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiModelCapabilities.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiModelCapabilities.write }
}

extension FfiModelSource: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiModelSource.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiModelSource.write }
}

extension FfiPermissionState: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiPermissionState.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiPermissionState.write }
}

extension FfiRecordingTrigger: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiRecordingTrigger.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiRecordingTrigger.write }
}

extension FfiLearnedWord: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiLearnedWord.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiLearnedWord.write }
}

extension FfiStyleChoice: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiStyleChoice.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiStyleChoice.write }
}

extension FfiUpdateChannel: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiUpdateChannel.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiUpdateChannel.write }
}

extension FfiBuildChannel: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiBuildChannel.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiBuildChannel.write }
}

extension FfiUpdateSettings: BindingRecord, @retroactive Codable {
    nonisolated static var readValue: (inout (data: Data, offset: Int)) throws -> Self { FfiConverterTypeFfiUpdateSettings.read }
    nonisolated static var writeValue: (Self, inout [UInt8]) -> Void { FfiConverterTypeFfiUpdateSettings.write }
}
#endif

nonisolated struct PanelRequest: Codable {
    let id: UUID
    let operation: EngineOperation
}

nonisolated enum PanelMessage: Codable {
    case result(UUID, Data)
    case failure(UUID, String)
    case event(EngineEvent)
    case menu(CGRect)
    case openWindow, chooseModel, helperSettings
}

nonisolated struct PanelSession: Codable {
    var paused = false
    var progress: [DownloadProgress] = []
    /// What the resident process knew before it was asked. Nil until its first read has ended.
    var permissions: [PermissionKind: PermissionState]?
    var status: EngineStatus?
}

nonisolated struct ModelInventory: Codable {
    let catalog: [ModelSpec]
    let installed: [InstalledModel]
    let diskBytes: UInt64
}

// FileHandle writes can block on a full pipe. Keep them off both main threads.
nonisolated final class PipeWriter: Sendable {
    private let queue = DispatchQueue(label: "app.inflect.panel-writes")
    private let output: FileHandle

    init(_ output: FileHandle) { self.output = output }

    func close() {
        queue.async { [output] in try? output.close() }
    }

    func send(_ message: some Encodable & Sendable) {
        queue.async { [output] in
            do {
                var data = try JSONEncoder().encode(message)
                data.append(10)
                try output.write(contentsOf: data)
            } catch {
                // End the session so the reader sees EOF even if encoding failed.
                try? output.close()
            }
        }
    }
}

// A dedicated reader handles replies even while the panel is waiting on a
// synchronous store mutation. Network and model work may complete out of order.
nonisolated final class PanelConnection: @unchecked Sendable {
    private let output: PipeWriter
    private let packets: Int32
    init() {
        // Preserve stdout for packets and send ordinary app diagnostics to stderr.
        packets = dup(STDOUT_FILENO)
        output = PipeWriter(FileHandle(fileDescriptor: packets, closeOnDealloc: true))
        dup2(STDERR_FILENO, STDOUT_FILENO)
    }

    /// Replaces this process with a fresh one that keeps its pid and its pipes. Returns only on failure.
    func startOver(_ executable: URL, _ arguments: [String]) {
        for descriptor in 3..<getdtablesize() where descriptor != packets { _ = fcntl(descriptor, F_SETFD, FD_CLOEXEC) }
        dup2(packets, STDOUT_FILENO)
        var argv = ([executable.path] + arguments).map { strdup($0) } + [nil]
        execv(executable.path, &argv)
        for pointer in argv { free(pointer) }
        dup2(STDERR_FILENO, STDOUT_FILENO)
    }
    private let lock = NSCondition()
    private var replies: [UUID: Result<Data, EngineFailure>] = [:]
    /// Clicks and other requests read from the agent that the main thread has not got to.
    private var unhandled = 0

    func listen(_ receive: @escaping @MainActor @Sendable (PanelMessage) -> Void) {
        DispatchQueue.global(qos: .userInitiated).async { [self] in
            while let line = readLine() {
                guard let message = try? JSONDecoder().decode(PanelMessage.self, from: Data(line.utf8)) else { exit(1) }
                switch message {
                case let .result(id, data): finish(id, .success(data))
                case let .failure(id, text): finish(id, .failure(EngineFailure(message: text)))
                case .event: DispatchQueue.main.async { receive(message) }
                case .menu, .openWindow, .chooseModel, .helperSettings:
                    lock.withLock { unhandled += 1 }
                    DispatchQueue.main.async { [self] in
                        lock.withLock { unhandled -= 1 }
                        receive(message)
                    }
                }
            }
            exit(0)
        }
    }

    private func finish(_ id: UUID, _ reply: Result<Data, EngineFailure>) {
        lock.lock()
        replies[id] = reply
        lock.broadcast()
        lock.unlock()
    }

    func call<T: Decodable>(_ operation: EngineOperation) throws -> T { try answer(to: send(operation)) }

    private func send(_ operation: EngineOperation) -> UUID {
        let id = UUID()
        output.send(PanelRequest(id: id, operation: operation))
        return id
    }

    private func answer<T: Decodable>(to id: UUID) throws -> T {
        lock.lock()
        while replies[id] == nil { lock.wait() }
        let reply = replies.removeValue(forKey: id)
        lock.unlock()
        guard let reply else { throw EngineFailure(message: "No response from Onset.") }
        return try JSONDecoder().decode(T.self, from: reply.get())
    }

    /// Sends before it leaves the caller's thread, so requests go out in the order they were made.
    func run<T: Decodable & Sendable>(_ operation: EngineOperation) async throws -> T {
        try await wait(for: send(operation))
    }

    @concurrent private func wait<T: Decodable & Sendable>(for id: UUID) async throws -> T { try answer(to: id) }

    /// Tells the agent that this process starts over, so that it holds what it has to say. False
    /// when a click came before that and still waits here: starting over would lose it.
    func mayStartOver() throws -> Bool {
        try perform(.restarting)
        // The answer came last, so every earlier message has been read.
        if lock.withLock({ unhandled == 0 }) { return true }
        post(.ready)
        return false
    }

    func menuFrame(_ frame: CGRect?) {
        post(.menuFrame(frame))
    }

    func quit() { post(.quit) }

    /// Sends an operation that has no answer.
    func post(_ operation: EngineOperation) {
        _ = send(operation)
    }

    func perform(_ operation: EngineOperation) throws {
        let _: Bool = try call(operation)
    }
}
