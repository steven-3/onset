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
    /// `text` and `mode`: what the app made of the words, and for which mode.
    func finish(_ heard: String, text: String? = nil, mode: String = "", problem: ListeningProblem? = nil) {
        isActive = false
        phase = problem.map(DictationSession.Phase.failed) ?? .idle
        onFinish?(DictationResult(heard: heard, text: text ?? heard, mode: mode, seconds: seconds, problem: problem))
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

    /// How much of its text the app shows a keyboard.
    var shows: (String) -> String = { $0 }

    var text: String { before + after }
    var textBeforeCursor: String? { shows(reported ?? before) }
    var textAfterCursor: String? { after }
    /// The app stops telling the keyboard about changes, until `catchUp`.
    func fallBehind() { reported = before }
    func catchUp() { reported = nil }
    func report(_ text: String) { reported = text }

    func insertText(_ text: String) {
        onChange()
        selectedText = nil
        before += text
    }
    func deleteBackward() {
        onChange()
        if selectedText != nil { selectedText = nil } else { before.backspace() }
    }
}

extension String {
    /// As UIKit does it: one vowel or tone mark at a time in Hindi and Thai, a whole character elsewhere.
    mutating func backspace() {
        guard let last else { return }
        let hasMarks = last.unicodeScalars.contains { (0x0900...0x0E7F).contains($0.value) }
        if hasMarks { unicodeScalars.removeLast() } else { removeLast() }
    }

    /// All that some apps show of the text before the cursor.
    var currentSentence: String {
        let parts = components(separatedBy: ". ")
        return parts.last?.isEmpty == true ? parts.suffix(2).joined(separator: ". ") : parts.last ?? ""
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
    var drafts: Drafts
    let vocabulary: Vocabulary
    /// What the app heard for a keyboard that iOS ended.
    var unclaimed: LeftWords?
    private var leftovers = Leftovers()
    let app = SpokenDictation()
    var isAppReady = false
    var feels: [BarFeel] = []
    var opened: [Destination] = []
    var announced: [String] = []
    var starts: [BarModel.Start] = []
    /// The language model. Nothing: it answers at once.
    var rewrite: ((String) async -> String)?
    private var answer: CheckedContinuation<String, Never>?
    private(set) var bar: BarModel!
    private let folder: URL

    init() {
        let name = "bar-\(UUID().uuidString)"
        folder = FileManager.default.temporaryDirectory.appending(path: name)
        history = Dictations(folder: folder.appending(path: "History"))
        drafts = Drafts(folder: LinkFolder(url: folder.appending(path: "Link")))
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        vocabulary = Vocabulary(file: folder.appending(path: "vocabulary.json"))
        preferences = Preferences(UserDefaults(suiteName: name)!)
        preferences.mode = "clean"
        bar = newBar()
        bar.handle(.appeared(hasFullAccess: true))
    }

    func newBar() -> BarModel {
        BarModel(.init(
            field: field, inPlace: { [voice] in voice }, app: app, isAppReady: { [weak self] in self?.isAppReady == true },
            clean: { [weak self] heard, mode in await self?.rewrite?(heard) ?? Self.tidy(heard, mode) },
            rules: Self.tidy, history: history, drafts: drafts, unclaimed: { [weak self] in self?.unclaimed },
            preferences: preferences, vocabulary: vocabulary, clock: clock, leftovers: leftovers,
            open: { [weak self] in self?.opened.append($0) }, feel: { [weak self] in self?.feels.append($0) },
            announce: { [weak self] in self?.announced.append($0) },
            started: { [weak self] in self?.starts.append($0) }))
    }
    /// iOS makes a new keyboard in the same process.
    func replaceBar() { bar = newBar() }
    /// iOS ends the process, and the next keyboard knows only what is in files.
    func killKeyboard() {
        clock.wake(at: nil) {}
        leftovers = Leftovers()
        (voice.isActive, app.isActive) = (false, false)
        replaceBar()
        bar.handle(.appeared(hasFullAccess: true))
    }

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

    /// The words that wait in a file because History is off, however old.
    var draft: String? {
        try? String(contentsOf: drafts.folder.url.appending(path: LinkFolder.File.draft.rawValue), encoding: .utf8)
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
