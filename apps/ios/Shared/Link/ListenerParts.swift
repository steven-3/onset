import Foundation

extension Listener {
    struct Parts {
        /// `source` opens the app's microphone, and must not end other apps' sound: iOS refuses a
        /// background start that would.
        var speech: DictationSession.Parts
        var folder = LinkFolder.shared
        var signals: any Signals = DarwinSignals()
        var timing = LinkTiming()
        var limits = Limits()
        var history = Dictations()
        var savesHistory: () -> Bool = { Preferences().saveHistory }
        /// How long the microphone stays open after a dictation, from Settings. Nothing: not at all.
        var stayReady: () -> Duration? = { nil }
        /// False when iOS refused.
        var copy: (String) -> Bool
        var glance: any GlanceDisplay
        /// Asks iOS for time to finish. Calling the answer gives it back. `timeIsUp`: iOS wants it back,
        /// and stops the app right after.
        var stayAwake: (_ timeIsUp: @escaping () -> Void) -> () -> Void = { _ in {} }
    }

    struct Limits {
        /// Nobody says a word after pressing the Action Button.
        var noWord = 8.0
        /// The same after a handoff, while the user is on the way back.
        var noWordInHandoff = 30.0
        var silence = 30.0
        var opening = 5.0
        var done = Duration.seconds(4)
        /// The longest wait for the sound that is on its way when Stop is pressed.
        var tail = Duration.milliseconds(200)
    }

    /// What became of the last dictation.
    struct Outcome: Equatable {
        let id: UUID
        let purpose: DictationPurpose
        let result: DictationResult
        /// The text is on the clipboard, or the keyboard or a note has it.
        var delivered: Bool
    }

    /// Nothing is left to show: whoever asked has the words, or threw them away.
    var isOver: Bool { phase == .idle && outcome?.delivered != false }
}
