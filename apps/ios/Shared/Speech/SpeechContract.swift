import Foundation

/// Sound for the recognizer: mono, 16 kHz, -1...1.
typealias Samples = [Float]

/// A microphone. The keyboard, the app and the tests each have their own way to one.
protocol AudioSource: AnyObject {
    /// Opens the microphone. The stream ends after `stop`, once the last samples are delivered.
    func start() async throws -> AsyncThrowingStream<Samples, any Error>
    func stop() async
    /// Puts an empty piece into the stream, behind all sound recorded so far, however much of it
    /// nobody has read yet. False when there is no stream to put it into.
    func mark() -> Bool
}

extension AudioSource {
    func mark() -> Bool { false }
}

nonisolated extension AsyncThrowingStream<Samples, any Error>.Continuation {
    func mark() -> Bool {
        if case .enqueued = yield([]) { true } else { false }
    }
}

/// Words so far. `settled` no longer changes; `open` still may.
nonisolated struct HeardWords: Equatable, Sendable {
    /// A word, or a few, and when it was said, in seconds from the start of the sound. Some
    /// recognizers and some words have no time.
    struct Piece: Equatable, Sendable {
        var text: String
        var time: ClosedRange<Double>?
    }

    var settledPieces: [Piece] = []
    var openPieces: [Piece] = []

    init(settled: String = "", open: String = "") {
        if !settled.isEmpty { settledPieces = [Piece(text: settled)] }
        if !open.isEmpty { openPieces = [Piece(text: open)] }
    }

    var settled: String { settledPieces.map(\.text).joined() }
    var open: String { openPieces.map(\.text).joined() }
    var text: String { (settled + open).trimmingCharacters(in: .whitespacesAndNewlines) }
}

/// Speech to text. One recognizer serves one dictation.
protocol Recognizer: AnyObject {
    func start(language: Locale, hints: [String]) async throws -> AsyncThrowingStream<HeardWords, any Error>
    /// Sound may come before `start` has returned. The recognizer keeps it and hears it first.
    func feed(_ samples: Samples) async
    /// No more sound will come. Returns every word heard.
    func finish() async throws -> HeardWords
    func cancel() async
}

/// Why a dictation could not start, or stopped by itself. The words shown to the user live in
/// the keyboard and the app.
enum ListeningProblem: Error, Equatable, Sendable {
    case microphoneDenied
    case fullAccessNeeded
    /// This iOS does not let the keyboard listen. The app can.
    case needsApp
    /// The microphone is open and delivers nothing but zeros.
    case silent
    case interrupted
    case languageUnavailable
    case speechUnavailable
    case failed(String)
}

struct DictationResult: Equatable, Sendable {
    var heard: String
    /// Empty when nobody wrote it: nothing was left of the words, or the app that heard them died.
    var text: String
    var mode: String
    var seconds: Double
    /// Set when the dictation ended by itself. The words heard until then are in `text`.
    var problem: ListeningProblem?
}
