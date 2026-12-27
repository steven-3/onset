// The Swift side of blood/ffi/host.blood: two helpers that every call to the engine goes through,
// and then each call in a line or two.
import Foundation
import OnsetProof

/// A trap in Blood ended the call. The app goes on.
struct Trapped: Error { let message: String }

/// The engine said no, with a reason of its own.
struct Refused<Reason: Decodable & Sendable>: Error { let reason: Reason }

/// Runs a call and looks whether it trapped. The record is of this thread and of the last call on it.
func checked<Result>(_ call: () -> Result) throws(Trapped) -> Result {
    let result = call()
    guard onset_last_trap_code() == 0 else { throw Trapped(message: String(cString: onset_last_trap_msg())) }
    return result
}

/// Runs a call that hands its answer to `reply`.
func answer<Answer: Decodable>(_ call: (UnsafePointer<onset_ffi_host_Reply>) -> Int32) throws -> Answer {
    var answer = Data()
    let status = try withUnsafeMutablePointer(to: &answer) { answer in
        var reply = onset_ffi_host_Reply(context: answer) { context, bytes, length in
            guard let context, let bytes else { return }
            context.assumingMemoryBound(to: Data.self).pointee.append(bytes, count: length)
        }
        return try checked { call(&reply) }
    }
    guard status == 1 else { throw Refused(reason: try JSONDecoder.snake.decode(Failure.self, from: answer)) }
    return try JSONDecoder.snake.decode(Answer.self, from: answer)
}

/// The same with a question of more than numbers.
func ask<Answer: Decodable>(
    _ question: some Encodable, _ call: (UnsafePointer<UInt8>?, Int, UnsafePointer<onset_ffi_host_Reply>) -> Int32
) throws -> Answer {
    let question = try JSONEncoder.snake.encode(question)
    return try question.withUnsafeBytes { question in
        try answer { call(question.bindMemory(to: UInt8.self).baseAddress, question.count, $0) }
    }
}

extension JSONEncoder {
    static let snake = { let coder = JSONEncoder(); coder.keyEncodingStrategy = .convertToSnakeCase; return coder }()
}

extension JSONDecoder {
    static let snake = { let coder = JSONDecoder(); coder.keyDecodingStrategy = .convertFromSnakeCase; return coder }()
}

struct HistoryQuery: Encodable { var search: String?; var modeId: String?; var limit: UInt32?; var offset: UInt32?; var beforeId: String? }
struct AppContext: Decodable, Sendable { let bundleId: String?; let appName: String; let windowTitle: String?; let isSecureField: Bool }
enum NotPastedReason: String, Decodable, Sendable { case deliveryFailed = "DeliveryFailed", secureField = "SecureField" }

struct HistoryEntry: Decodable, Sendable {
    let id: String; let createdAt: UInt64; let rawText: String; let finalText: String
    let app: AppContext?; let status: HistoryStatus; let blockedBy: String?
}

// A case without fields is a word in JSON and one with fields an object, which `Codable` does not
// read by itself. Each such type says its cases once more here.
enum HistoryStatus: Decodable, Sendable {
    case delivered, cancelled, notPasted(NotPastedReason)
    private struct Fields: Decodable { struct NotPasted: Decodable { let reason: NotPastedReason }; let NotPasted: NotPasted }
    init(from decoder: Decoder) throws {
        switch try? decoder.singleValueContainer().decode(String.self) {
        case "Delivered": self = .delivered
        case "Cancelled": self = .cancelled
        default: self = .notPasted(try Fields(from: decoder).NotPasted.reason)
        }
    }
}

struct Message: Decodable, Sendable { let message: String }
struct Failure: Decodable, Sendable { let Io: Message?; let NotImplemented: Message? }

/// One of these is there.
struct Event: Decodable, Sendable {
    struct Text: Decodable, Sendable { let text: String }
    struct Entry: Decodable, Sendable { let entry: HistoryEntry }
    let PartialText: Text?; let DictationFinished: Entry?
}

final class Engine: Sendable {
    private let number: UInt64
    private let observer: Observer

    /// All three run on a thread of the engine. `ended` gets what the engine trapped on.
    init(
        level: @escaping @Sendable (Float, Float) -> Void = { _, _ in }, event: @escaping @Sendable (Event) -> Void = { _ in },
        ended: @escaping @Sendable (Trapped) -> Void = { _ in }
    ) throws {
        observer = Observer(level: level, event: event, ended: ended)
        var calls = onset_ffi_host_Observer(
            context: Unmanaged.passUnretained(observer).toOpaque(),
            level: { Observer.at($0)?.level($1, $2) },
            event: { context, bytes, length in
                guard let bytes else { return }
                // One that this version of the app does not know is no reason to stop.
                guard let event = try? JSONDecoder.snake.decode(Event.self, from: Data(bytes: bytes, count: length)) else { return }
                Observer.at(context)?.event(event)
            },
            ended: { Observer.at($0)?.ended(Trapped(message: String(cString: onset_last_trap_msg()))) })
        number = try checked { onset_proof_engine_start(&calls) }
    }

    /// Waits for the threads of the engine, so that none calls `observer` afterwards.
    deinit { onset_proof_engine_stop(number) }

    func dictate(_ on: Bool) throws { try checked { onset_proof_dictate(number, on) } }
    func trap() throws { try checked { onset_proof_trap_engine(number) } }
    func turns() throws -> UInt64 { try checked { onset_proof_engine_turns(number) } }

    /// `nil` once the engine has ended.
    func history(_ query: HistoryQuery) throws -> [HistoryEntry]? {
        try ask(query) { onset_proof_query_history(number, $0, $1, $2) }
    }
}

private final class Observer: Sendable {
    let level: @Sendable (Float, Float) -> Void
    let event: @Sendable (Event) -> Void
    let ended: @Sendable (Trapped) -> Void
    init(level: @escaping @Sendable (Float, Float) -> Void, event: @escaping @Sendable (Event) -> Void, ended: @escaping @Sendable (Trapped) -> Void) {
        self.level = level
        self.event = event
        self.ended = ended
    }
    static func at(_ context: UnsafeMutableRawPointer?) -> Observer? {
        context.map { Unmanaged<Observer>.fromOpaque($0).takeUnretainedValue() }
    }
}
