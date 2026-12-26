import Foundation

/// A dictation in the Island and on the Lock Screen: what stays the same while it runs.
nonisolated struct DictationActivity: Codable, Hashable, Sendable {
    /// Words of the engine, from the app. The widgets do not carry the engine for them.
    struct Said: Codable, Hashable, Sendable {
        var listening, rewriting, copiedToClipboard, copied, copy: String

        /// For an activity that an older version of the app began, which brought no words along. A
        /// test holds them to the engine's.
        static let older = Said(
            listening: "Listening…", rewriting: "Cleaning up", copiedToClipboard: "Copied to clipboard",
            copied: "Copied", copy: "Copy")
    }

    var said: Said
}

nonisolated extension DictationActivity {
    init(from decoder: any Decoder) throws {
        let kept = try decoder.container(keyedBy: CodingKeys.self)
        said = try kept.decodeIfPresent(Said.self, forKey: .said) ?? .older
    }
}
