// The Swift side of blood/mobile/exports.blood, with the names and shapes that UniFFI makes for the
// Rust library, so that the app cannot tell the two apart. scripts/build-ios-core.sh copies this
// into Sources/OnsetText.
//
// A trap in Blood ends the call and not the program. No words may be lost over it, so every answer
// has a fallback here: the text as it was heard, no question for the language model, nothing learned.
import Foundation
import OnsetTextFFI
import os

/// A mode as the mode menu shows it.
public struct ModeInfo: Codable, Hashable, Sendable {
    public var id: String
    public var name: String
    public var summary: String
    public var example: String?
    /// A language model improves this mode. Without one the rules still clean the text.
    public var rewrites: Bool

    public init(id: String, name: String, summary: String, example: String?, rewrites: Bool) {
        (self.id, self.name, self.summary, self.example, self.rewrites) = (id, name, summary, example, rewrites)
    }
}

/// A word the user taught Onset, and what the recognizer tends to hear instead.
public struct Term: Codable, Hashable, Sendable {
    public var id: String
    public var term: String
    public var heardAs: [String]

    public init(id: String, term: String, heardAs: [String]) {
        (self.id, self.term, self.heardAs) = (id, term, heardAs)
    }
}

public struct CleanText: Codable, Hashable, Sendable {
    public var text: String
    /// The ids of the vocabulary terms that changed or confirmed a word.
    public var matchedTerms: [String]

    public init(text: String, matchedTerms: [String]) { (self.text, self.matchedTerms) = (text, matchedTerms) }
}

/// What to ask an on-device language model. `source` goes back to `acceptRewrite` with the answer.
public struct RewriteRequest: Codable, Hashable, Sendable {
    public var instructions: String
    public var prompt: String
    public var source: String

    public init(instructions: String, prompt: String, source: String) {
        (self.instructions, self.prompt, self.source) = (instructions, prompt, source)
    }
}

/// The text around the cursor right after a dictation went in, and as it is now.
public struct FieldEdit: Codable, Hashable, Sendable {
    public var vocabulary: [Term]
    public var inserted: String
    public var before: String
    public var after: String
    public var beforeNow: String
    public var afterNow: String

    public init(vocabulary: [Term], inserted: String, before: String, after: String, beforeNow: String, afterNow: String) {
        (self.vocabulary, self.inserted) = (vocabulary, inserted)
        (self.before, self.after, self.beforeNow, self.afterNow) = (before, after, beforeNow, afterNow)
    }
}

public struct Correction: Codable, Hashable, Sendable {
    public var heard: String
    public var term: String

    public init(heard: String, term: String) { (self.heard, self.term) = (heard, term) }
}

/// What the iPhone's Settings call a setting, and the line under it.
public struct SettingLabel: Codable, Hashable, Sendable {
    public var id: String
    public var label: String
    public var help: String

    public init(id: String, label: String, help: String) { (self.id, self.label, self.help) = (id, label, help) }
}

/// The words every Onset app says the same way.
public struct SharedWords: Codable, Hashable, Sendable {
    public var listening = ""
    public var rewriting = ""
    public var textInserted = ""
    public var copiedToClipboard = ""
    public var notPasted = ""
    public var cancelled = ""
    public var historyOff = ""
    public var historyEmpty = ""
    public var searchHistory = ""
    public var today = ""
    public var yesterday = ""
    public var copy = ""
    public var copied = ""
    public var delete = ""
    public var fixWord = ""
    public var whatYouSaid = ""
    /// Before a word that Onset learned by itself.
    public var learned = ""
    public var undo = ""
    /// The names of two groups of settings.
    public var dictation = ""
    public var history = ""
}

// These three take nothing in, so one that fails does so for everybody and in the tests.

/// The settings the iPhone has: first those it shares with the desktop, then its own.
public func settingLabels() -> [SettingLabel] { answer { onset_mobile_setting_labels($0) } ?? [] }

public func words() -> SharedWords { answer { onset_mobile_words($0) } ?? SharedWords() }

/// The modes the menu lists, in order.
public func modes() -> [ModeInfo] { answer { onset_mobile_modes($0) } ?? [] }

/// The word the user corrected, given what Onset inserted and what the field holds now.
public func learnCorrection(inserted: String, edited: String) -> Correction? {
    let found: Correction?? = lend(inserted) { inserted, inserted_len in
        lend(edited) { edited, edited_len in
            answer { onset_mobile_learn_correction(inserted, inserted_len, edited, edited_len, $0) }
        }
    }
    return found ?? nil
}

/// The entry of the vocabulary that is new, or has more in it, when the user has put a name right in
/// what was inserted and gone on.
public func learnFromField(edit: FieldEdit) -> Term? {
    guard let json = try? JSONEncoder().encode(edit) else { return nil }
    let learned: Term?? = lend(String(decoding: json, as: UTF8.self)) { json, length in
        answer { onset_mobile_learn_from_field(json, length, $0) }
    }
    return learned ?? nil
}

/// Turns what the recognizer heard into the text to insert. Built once per vocabulary change, and
/// cheap to call, from any thread.
public final class TextEngine: Sendable {
    private struct Setup: Encodable {
        var vocabulary: [Term]
        var smartFormatting: Bool
        var language: String?
    }

    /// What Blood knows the engine by. 0 is none.
    private let number: UInt64

    /// `language` is the recognizer's language tag, such as `en-US`.
    public init(vocabulary: [Term], smartFormatting: Bool, language: String?) {
        func made(_ vocabulary: [Term]) -> UInt64 {
            let setup = Setup(vocabulary: vocabulary, smartFormatting: smartFormatting, language: language)
            guard let json = try? JSONEncoder().encode(setup) else { return 0 }
            return lend(String(decoding: json, as: UTF8.self)) { json, length in
                checked { onset_mobile_engine_new(json, length) } ?? 0
            }
        }
        let own = made(vocabulary)
        // The rules without the user's words are better than no rules.
        number = own == 0 && !vocabulary.isEmpty ? made([]) : own
    }

    deinit {
        if number != 0 { _ = checked { onset_mobile_engine_free(number) } }
    }

    /// The final text for `heard`. A mode this version does not know cleans like Clean. The text is
    /// empty only when `heard` held nothing but fillers. When Blood fails it is `heard`.
    public func clean(heard: String, mode: String) -> CleanText {
        lend(heard) { text, length in
            lend(mode) { mode, mode_len in
                answer { onset_mobile_clean(number, text, length, mode, mode_len, $0) }
            }
        } ?? CleanText(text: heard, matchedTerms: [])
    }

    /// Words worth telling a recognizer to expect.
    public func hints() -> [String] { answer { onset_mobile_hints(number, $0) } ?? [] }

    /// What to ask a language model, for a mode that wants one.
    public func rewriteRequest(heard: String, mode: String) -> RewriteRequest? {
        let request: RewriteRequest?? = lend(heard) { text, length in
            lend(mode) { mode, mode_len in
                answer { onset_mobile_rewrite_request(number, text, length, mode, mode_len, $0) }
            }
        }
        return request ?? nil
    }

    /// The model's text if it kept the speaker's meaning, or nothing, and then the rules text is the
    /// one to insert.
    public func acceptRewrite(source: String, answer written: String, mode: String) -> String? {
        let text: String?? = lend(source) { source, source_len in
            lend(written) { written, written_len in
                lend(mode) { mode, mode_len in
                    answer {
                        onset_mobile_accept_rewrite(
                            number, source, source_len, written, written_len, mode, mode_len, $0)
                    }
                }
            }
        }
        return text ?? nil
    }
}

#if DEBUG
/// A text with this in it makes the call it goes into trap, for `BrokenEngineTests`.
private let textThatTraps = "\u{F8FF}trap"
#endif

private let log = Logger(subsystem: "app.onset.dictation", category: "text")

/// Runs a call, or says why there is no result. The record of a trap is of this thread and of the
/// last call on it.
private func checked<Result>(_ call: () -> Result) -> Result? {
    let result = call()
    guard onset_last_trap_code() != 0 else { return result }
    // Where in the code and which numbers, never a text.
    log.fault("Blood trapped: \(String(cString: onset_last_trap_msg()), privacy: .public)")
    return nil
}

/// Runs a call that hands its answer to `reply`.
private func answer<Answer: Decodable>(
    _ call: (UnsafePointer<onset_ffi_host_Reply>) -> Int32
) -> Answer? {
    var json = Data()
    let status = withUnsafeMutablePointer(to: &json) { json in
        var reply = onset_ffi_host_Reply(context: json) { context, bytes, length in
            guard let context, let bytes else { return }
            context.assumingMemoryBound(to: Data.self).pointee.append(bytes, count: length)
        }
        return checked { call(&reply) }
    }
    guard status == 1 else { return nil }
    return try? JSONDecoder().decode(Answer.self, from: json)
}

/// The UTF-8 of `text`, for as long as `use` runs.
private func lend<Result>(_ text: String, _ use: (UnsafePointer<UInt8>?, Int) -> Result) -> Result {
    #if DEBUG
    // No bytes, but a length: Blood refuses that with a trap as it does any fault of its own.
    if text.contains(textThatTraps) { return use(nil, 1) }
    #endif
    var text = text
    return text.withUTF8 { use($0.baseAddress, $0.count) }
}
