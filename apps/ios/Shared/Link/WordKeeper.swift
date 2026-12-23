import Foundation

/// Puts the words of a finished dictation where they are not lost: History, and the clipboard. What
/// iOS will not let the app copy waits in a file of its own while "Tap to copy" is on offer, so it
/// outlives the app with History off too. So do the words of a dictation that iOS cut short.
struct WordKeeper {
    let folder: LinkFolder
    let history: Dictations
    let savesHistory: () -> Bool
    /// False when iOS refused.
    let copyText: (String) -> Bool

    func keep(_ outcome: Listener.Outcome) {
        // A dictation is kept in one place, and a note is one. Private words are kept nowhere.
        guard savesHistory(), outcome.purpose != .note, !outcome.purpose.isPrivate else { return }
        let origin: Dictation.Origin = switch outcome.purpose {
        case .keyboard, .handoff, .privateHandoff: .keyboard
        case .shortcut: .shortcut
        case .app, .note: .app
        }
        try? history.save(Dictation(
            id: outcome.id, heard: outcome.result.heard, text: outcome.result.text,
            mode: outcome.result.mode, seconds: outcome.result.seconds, origin: origin,
            delivered: outcome.delivered))
    }

    /// The keyboard took over, and keeps its own copy.
    func forget(_ id: UUID) { try? history.delete(id) }

    /// The same outcome, delivered if iOS allowed it. History says so too.
    func copy(_ outcome: Listener.Outcome) -> Listener.Outcome {
        guard copyText(outcome.result.text) else {
            try? folder.write(Waiting(outcome), to: .uncopied)
            return outcome
        }
        folder.remove(.uncopied)
        var copied = outcome
        copied.delivered = true
        keep(copied)
        return copied
    }

    /// The text that still waits to be copied.
    var uncopied: Listener.Outcome? { folder.read(Waiting.self, from: .uncopied)?.outcome }

    func dropUncopied() { folder.remove(.uncopied) }

    /// Words that are nowhere else, until the user has seen them.
    var rescued: [Listener.Outcome] { folder.read([Waiting].self, from: .rescued)?.map(\.outcome) ?? [] }

    func offer(_ rescued: [Listener.Outcome]) {
        guard !rescued.isEmpty else { return folder.remove(.rescued) }
        try? folder.write(rescued.map(Waiting.init), to: .rescued)
    }

    private struct Waiting: Codable {
        let id: UUID
        let purpose: DictationPurpose
        let heard, text, mode: String
        let seconds: Double

        init(_ outcome: Listener.Outcome) {
            (id, purpose) = (outcome.id, outcome.purpose)
            let result = outcome.result
            (heard, text, mode, seconds) = (result.heard, result.text, result.mode, result.seconds)
        }

        var outcome: Listener.Outcome {
            .init(id: id, purpose: purpose, result: DictationResult(
                heard: heard, text: text, mode: mode, seconds: seconds), delivered: false)
        }
    }
}
