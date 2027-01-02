import Foundation
import OnsetText

/// Every word the bar shows or speaks.
enum BarCopy {
    private static let shared = words()

    static let dictate = "Dictate"
    static let stop = "Stop"
    static let cancel = "Cancel"
    static let undo = "Undo"
    static let restore = "Restore"
    static let starting = "Starting…"
    static let rewriting = shared.rewriting
    static let keepAsSpoken = "Keep as spoken"
    static let inserted = shared.textInserted
    static let interrupted = "Interrupted"
    static let cancelled = shared.cancelled
    static let slideToCancel = "Slide to cancel"
    static let searchEmoji = "Search Emoji"
    static let noEmoji = "No emoji found"
    static let insertLast = "Insert last"
    static let fullAccessTitle = "Turn on Full Access"
    static let openSettings = "Open Settings"
    static let fullAccessSteps = [
        "Open Settings, then Apps, then Onset", "Tap Keyboards", "Turn on Allow Full Access",
    ]

    struct NoticeText: Equatable {
        var title: String
        var line: String
        var button: String?
        var symbol: String
    }

    static func text(for notice: Notice, didNotOpen: Bool = false) -> NoticeText {
        var text = switch notice {
        case .needsFullAccess: NoticeText(
            title: "Dictation needs Full Access", line: "The keys work without it.",
            button: "Show How", symbol: "mic.slash")
        case .microphoneNotAsked: NoticeText(
            title: "Onset needs the microphone", line: "Allow it once in the app.",
            button: "Open Onset", symbol: "mic.slash")
        case .microphoneDenied: NoticeText(
            title: "Microphone is off", line: "Turn it on for Onset in Settings.",
            button: openSettings, symbol: "mic.slash")
        case .microphoneBusy: NoticeText(
            title: "Microphone is in use", line: "Another app is using it.",
            button: dictate, symbol: "mic.slash")
        case .cannotRecord: NoticeText(
            title: "The keyboard can’t record", line: "Onset can listen instead.",
            button: "Open Onset", symbol: "mic.slash")
        case .recognizerFailed: NoticeText(
            title: "Listening didn’t start", line: "Try again in a moment.",
            button: dictate, symbol: "waveform")
        case .nothingHeard: NoticeText(
            title: "Nothing heard", line: "Check the microphone, then try again.",
            button: dictate, symbol: "mic")
        case .languageMissing: NoticeText(
            title: "Your language isn’t ready", line: "Get it once in the app.",
            button: "Open Onset", symbol: "waveform")
        case .wordsSafe(let afterClosing): NoticeText(
            title: "Your words are safe",
            line: afterClosing ? "The keyboard closed while you spoke." : "This text changed while you spoke.",
            button: "Insert", symbol: "checkmark.shield")
        case .learned(let learned): NoticeText(
            title: "\(shared.learned) \(learned.term.term)", line: "Onset spells it this way from now on.",
            button: undo, symbol: "checkmark")
        }
        if didNotOpen, case .open(let destination) = notice.button {
            text.line = destination == .settings
                ? "Open Settings, then Apps, then Onset." : "Open the Onset app, then come back."
        }
        return text
    }

    enum Spoken {
        static let mode = "Mode"
        static let modeHint = "Opens the list of modes"
        static let dictateHint = "Starts listening. Double-tap and hold to talk while holding"
        static let dictateNeedsAccess = "Dictate, needs Full Access"
        static let cancelHint = "Removes these words. You can restore them"
        static let keepHint = "Skips rewriting"
        static let undo = "Undo cleanup"
        static let undoHint = "Puts back your exact words"
        static let restore = "Restore words"
        static let liveWords = "Live words"
        static let readText = "Read text"
        static let compact = "Compact keyboard"
        static let closeSearch = "Close search"
        static let resize = "Change keyboard size"
        static func spoken(_ seconds: Int) -> String {
            Duration.seconds(seconds).formatted(.units(allowed: [.minutes, .seconds], width: .wide))
        }
    }
}
