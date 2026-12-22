import Foundation
@testable import Onset

/// A dictation the test speaks into.
@Observable
final class SpokenDictation: Dictating {
    var phase = DictationSession.Phase.idle
    var words = HeardWords()
    var levels: [Float] = []
    var seconds: Double = 0
    var isActive = false
    var starts = 0
    @ObservationIgnored var onWords: ((String) -> Void)?
    @ObservationIgnored var onFinish: ((DictationResult) -> Void)?
    /// What the recognizer says once the microphone is closed. Nothing: it never answers.
    @ObservationIgnored var last: String?
    @ObservationIgnored var stops = 0

    func start(mode: String) {
        guard !isActive else { return }
        starts += 1
        (words, seconds, phase, isActive) = (HeardWords(), 0, .starting, true)
    }
    func stop() {
        guard isActive, phase != .finishing else { return }
        stops += 1
        phase = .finishing
        if let last { finish(last) }
    }
    func cancel() -> String {
        (phase, isActive) = (.idle, false)
        return words.text
    }
    func dismiss() { phase = .idle }

    func say(_ text: String) {
        (phase, words) = (.listening, HeardWords(open: text))
        onWords?(text)
    }
    func finish(_ heard: String, problem: ListeningProblem? = nil) {
        isActive = false
        phase = problem.map(DictationSession.Phase.failed) ?? .idle
        onFinish?(DictationResult(heard: heard, text: heard, mode: "", seconds: seconds, problem: problem))
    }
}

/// A text field in another app.
final class HostTextField: HostField {
    var before = ""
    var after = ""
    var selectedText: String?
    var fieldID: UUID? = UUID()
    var takesLiveWords = true
    var isPrivate = false
    /// Runs before every change, to see what is true at that moment.
    var onChange: () -> Void = {}
    private var reported: String?

    var text: String { before + after }
    var textBeforeCursor: String? { reported ?? before }
    var textAfterCursor: String? { after }
    /// The app stops telling the keyboard about changes, until `catchUp`.
    func fallBehind() { reported = before }
    func catchUp() { reported = nil }

    func insertText(_ text: String) {
        onChange()
        selectedText = nil
        before += text
    }
    func deleteBackward() {
        onChange()
        if !before.isEmpty { before.removeLast() }
    }
}

final class HandClock: BarClock {
    private(set) var now: TimeInterval = 100
    private var due: (TimeInterval, () -> Void)?
    func wake(at time: TimeInterval?, _ action: @escaping () -> Void) { due = time.map { ($0, action) } }

    func pass(_ seconds: TimeInterval) {
        let end = now + seconds
        while let (time, action) = due, time <= end {
            due = nil
            now = max(now, time)
            action()
        }
        now = end
    }
}

/// A keyboard with everything around it, driven the way a hand and a voice would.
@MainActor
final class BarBench {
    let voice = SpokenDictation()
    let field = HostTextField()
    let clock = HandClock()
    let history: Dictations
    let preferences: Preferences
    let memory: KeyboardMemory
    let leftovers = Leftovers()
    var running: SpokenDictation?
    var feels: [BarFeel] = []
    var opened: [Destination] = []
    var announced: [String] = []
    /// The language model. Nothing: it answers at once.
    var rewrite: ((String) async -> String)?
    private var answer: CheckedContinuation<String, Never>?
    private(set) var bar: BarModel!
    private let folder: URL

    init() {
        let name = "bar-\(UUID().uuidString)"
        folder = FileManager.default.temporaryDirectory.appending(path: name)
        history = Dictations(folder: folder.appending(path: "History"))
        preferences = Preferences(UserDefaults(suiteName: name)!)
        memory = KeyboardMemory(UserDefaults(suiteName: name + "-memory")!)
        preferences.mode = "clean"
        bar = newBar()
        bar.handle(.appeared(hasFullAccess: true))
    }

    func newBar() -> BarModel {
        BarModel(.init(
            field: field, session: { [voice] in voice }, running: { [weak self] in self?.running },
            clean: { [weak self] heard, mode in await self?.rewrite?(heard) ?? Self.tidy(heard, mode) },
            rules: Self.tidy, history: history, preferences: preferences, clock: clock,
            leftovers: leftovers, memory: memory,
            open: { [weak self] in self?.opened.append($0) }, feel: { [weak self] in self?.feels.append($0) },
            announce: { [weak self] in self?.announced.append($0) }))
    }
    func replaceBar() { bar = newBar() }

    /// “see you” becomes “See you.” in Clean and “see you” in Raw.
    nonisolated static func tidy(_ heard: String, _ mode: String) -> String {
        if mode == "raw" { return heard }
        let text = heard.replacingOccurrences(of: "um ", with: "")
        return text == "um" ? "" : text.prefix(1).uppercased() + text.dropFirst() + (mode == "casual" ? "" : ".")
    }

    /// The language model thinks until `answerRewrite`.
    func holdRewrite() { rewrite = { [weak self] _ in await withCheckedContinuation { self?.answer = $0 } } }
    func answerRewrite(_ text: String) async {
        answer?.resume(returning: text)
        answer = nil
        await settle()
    }

    var state: BarState { bar.state }
    var saved: Dictation? { history.newest() }

    func tapDictate() {
        bar.handle(.talkPressed)
        clock.pass(0.05)
        bar.handle(.talkReleased)
    }
    func say(_ words: String...) {
        for text in words {
            voice.say(text)
            field.onChange()
            bar.handle(.fieldChanged)
        }
    }
    /// Lets the text come back from the language model.
    func settle() async {
        for _ in 0..<50 { await Task.yield() }
    }
    func dictate(_ words: String, last: String? = nil) async {
        tapDictate()
        say(words)
        voice.last = last ?? words
        bar.handle(.talkPressed)
        bar.handle(.talkReleased)
        await settle()
        bar.handle(.fieldChanged)
    }
}
