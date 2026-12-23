import Foundation

/// What the keyboard and the Onset app write for each other. Each file has one writer, appears
/// complete or not at all, and is read again whenever a `Signal` says so, so a signal that is
/// lost, late or doubled changes nothing but the moment.

/// `app.json`, written by the app only.
struct AppNote: Codable, Equatable {
    /// The app process that wrote this. Another value means that process is gone.
    var launch: UUID
    /// Goes up with every write, so a reader knows when to read again.
    var revision = 0
    var dictation: SharedDictation?
}

/// A dictation the app runs, as the keyboard sees it.
struct SharedDictation: Codable, Equatable {
    enum Stage: String, Codable { case starting, listening, finishing, ended }

    let id: UUID
    var mode: String
    var purpose: DictationPurpose
    var stage = Stage.starting
    var settled = ""
    var open = ""
    var end: End?

    struct End: Codable, Equatable {
        var heard: String
        var text: String
        var seconds: Double
        var problem: SharedProblem?
        /// `LinkClock` time.
        var at: Double
    }

    var words: HeardWords { HeardWords(settled: settled, open: open) }

    var withoutWords: SharedDictation {
        var dictation = self
        (dictation.settled, dictation.open) = ("", "")
        return dictation
    }
}

/// Where the words of a dictation go.
enum DictationPurpose: String, Codable, Sendable {
    /// Dictate was tapped in the keyboard while the app was ready.
    case keyboard
    /// The keyboard opened the app because it could not listen itself.
    case handoff
    /// The same for a password, a one-time code or a card number. No file of the app gets these words,
    /// and they are gone once the keyboard has them, or a minute later.
    case privateHandoff
    /// The Action Button, Control Center or a shortcut: to the clipboard.
    case shortcut
    /// The app's own Dictate button: to the clipboard.
    case app
    /// Into a note, which saves the words itself while they come.
    case note

    var isForKeyboard: Bool { self == .keyboard || isHandoff }
    var isHandoff: Bool { self == .handoff || isPrivate }
    var isPrivate: Bool { self == .privateHandoff }
}

/// `keyboard.json`, written by the keyboard only: the last few things it asked for.
struct KeyboardNote: Codable, Equatable {
    var requests: [KeyboardRequest] = []

    static let kept = 12
}

struct KeyboardRequest: Codable, Equatable {
    enum Ask: Codable, Equatable {
        case start(mode: String)
        case stop
        case cancel
        /// The keyboard shows it in its field, so it is no other keyboard's.
        case show
        /// The keyboard has the words. The app may forget them.
        case took
    }

    /// Goes up with every request. The app acts on a number once.
    let number: Int
    let dictation: UUID
    let ask: Ask
    /// `LinkClock` time.
    let at: Double
}

/// `app-pulse.json` and `keyboard-pulse.json`: proof that a process lives, several times a second.
nonisolated struct Beat: Codable, Equatable, Sendable {
    var launch: UUID
    /// `LinkClock` time.
    var at: Double
    var revision = 0
    /// The app has the microphone open and would start for the keyboard without being opened.
    var isReady = false
    var levels: [Float] = []
    var seconds = 0.0
}

/// `ListeningProblem` on its way between the processes.
struct SharedProblem: Codable, Equatable {
    var name: String
    var message: String?

    init(_ problem: ListeningProblem) {
        switch problem {
        case .microphoneDenied: name = "microphoneDenied"
        case .fullAccessNeeded: name = "fullAccessNeeded"
        case .needsApp: name = "needsApp"
        case .silent: name = "silent"
        case .interrupted: name = "interrupted"
        case .languageUnavailable: name = "languageUnavailable"
        case .speechUnavailable: name = "speechUnavailable"
        case .failed(let message): (name, self.message) = ("failed", message)
        }
    }

    var problem: ListeningProblem {
        switch name {
        case "microphoneDenied": .microphoneDenied
        case "fullAccessNeeded": .fullAccessNeeded
        case "needsApp": .needsApp
        case "silent": .silent
        case "interrupted": .interrupted
        case "languageUnavailable": .languageUnavailable
        case "speechUnavailable": .speechUnavailable
        default: .failed(message ?? "")
        }
    }
}
