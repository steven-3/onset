import Foundation

/// How long a dictation goes on without the user saying or tapping anything.
struct Patience {
    enum Verdict { case goOn, nothingHeard, finish }

    var firstWord = Tokens.Seconds.noSpeech
    var pause = 30.0
    var longest = 300.0

    private var words = ""
    private var lastChange = 0.0

    init() {}

    /// `seconds` is the time the microphone has been open.
    mutating func judge(words now: String, at seconds: Double) -> Verdict {
        if now != words { (words, lastChange) = (now, seconds) }
        if words.isEmpty { return seconds >= firstWord ? .nothingHeard : .goOn }
        return seconds >= longest || seconds - lastChange >= pause ? .finish : .goOn
    }
}
