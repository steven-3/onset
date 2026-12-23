import Foundation
import Testing
@testable import Onset

/// A folder and a settings store nothing else uses.
struct Scratch {
    let folder = FileManager.default.temporaryDirectory.appending(path: "onset-\(UUID().uuidString)")
    let store: UserDefaults
    let settings: AppSettings
    let library: Library
    var history: Dictations { Dictations(folder: folder.appending(path: "History")) }

    init() {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        store = UserDefaults(suiteName: "onset-test-\(UUID().uuidString)")!
        settings = AppSettings(store)
        library = Library(
            history: Dictations(folder: folder.appending(path: "History")),
            vocabulary: Vocabulary(file: folder.appending(path: "vocabulary.json")),
            notes: Notes(folder: folder.appending(path: "Notes")),
            drafts: Drafts(folder: LinkFolder(url: folder.appending(path: "Link"))))
    }

    /// What the keyboard does, in its own process.
    @discardableResult
    func keyboardSaves(_ text: String, daysAgo: Double = 0) throws -> Dictation {
        let dictation = Dictation.sample(text, daysAgo: daysAgo)
        try history.save(dictation)
        return dictation
    }
}

extension Dictation {
    static func sample(_ text: String, daysAgo: Double = 0, heard: String? = nil) -> Dictation {
        Dictation(date: Date(timeIntervalSinceNow: -daysAgo * 86_400), heard: heard ?? text, text: text,
                  mode: "clean", seconds: 4, origin: .keyboard, delivered: true)
    }
}

/// A dictation the test speaks.
final class FakeSession: Dictating {
    var phase = DictationSession.Phase.idle
    var words = HeardWords()
    var levels: [Float] = []
    var seconds = 0.0
    var isActive = false
    var onWords: ((String) -> Void)?
    var onFinish: ((DictationResult) -> Void)?
    var final: DictationResult?
    /// The words of the last start go into a note.
    private(set) var isNote = false
    /// Another one with every start.
    private(set) var id = UUID()

    func start(mode: String) {
        id = UUID()
        (isActive, phase, words, seconds, isNote) = (true, .listening, HeardWords(), 0, false)
    }
    func startNote(mode: String) {
        start(mode: mode)
        isNote = true
    }
    func stop() { if let final { end(final) } }
    func cancel() -> String {
        (isActive, phase) = (false, .idle)
        return words.text
    }
    func dismiss() {}
    func end(_ result: DictationResult) {
        (isActive, phase) = (false, .idle)
        onFinish?(result)
    }
}

func until(_ condition: () -> Bool) async -> Bool {
    for _ in 0..<400 where !condition() { try? await Task.sleep(for: .milliseconds(5)) }
    return condition()
}

extension AppModel {
    /// The button of the line at the bottom.
    func tapToast() throws {
        let takeBack = try #require(toast?.takeBack)
        takeBack()
    }
}
