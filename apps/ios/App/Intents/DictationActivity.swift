import ActivityKit

/// A dictation in the Island and on the Lock Screen.
nonisolated struct DictationActivity: ActivityAttributes {
    typealias ContentState = Glance

    /// Words of the engine, from the app. The widgets do not carry the engine for them.
    struct Said: Codable, Hashable {
        var listening, rewriting, copiedToClipboard, copied, copy: String
    }

    /// None in an activity that an older version of the app began.
    var said: Said?
}
