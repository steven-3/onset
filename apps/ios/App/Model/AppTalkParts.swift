import Foundation

extension AppTalk {
    struct Parts {
        var session: any Dictating
        /// Which dictation runs in `session`, or ran last. The keyboard and the Action Button may start
        /// theirs there too. Without them it is always the app's own.
        var running: () -> UUID? = { alone }
        /// What became of the dictation that ended last, when `onFinish` comes.
        var ended: () -> Ended? = { Ended(id: alone, isKept: false, delivered: false, isForKeyboard: false) }
        var clean: (_ heard: String, _ mode: String) async -> String
        /// Puts text on the clipboard. False when it did not get there.
        var copy: (String) -> Bool
        /// How often the open microphone is looked at.
        var tick: Duration = .milliseconds(250)

        private static let alone = UUID()
    }

    struct Ended {
        let id: UUID
        /// The session saved and copied the words itself. Those of a note it leaves to the app.
        var isKept = true
        /// The text got to the clipboard, or to the keyboard.
        let delivered: Bool
        let isForKeyboard: Bool
    }
}

extension AppTalk.Parts {
    /// Dictating with the app's one listener.
    init(
        listener: Listener, clean: @escaping (_ heard: String, _ mode: String) async -> String,
        copy: @escaping (String) -> Bool
    ) {
        self.init(
            session: listener, running: { listener.dictation },
            ended: {
                listener.outcome.map {
                    .init(id: $0.id, isKept: $0.purpose != .note, delivered: $0.delivered,
                          isForKeyboard: $0.purpose.isForKeyboard)
                }
            }, clean: clean, copy: copy)
    }
}
