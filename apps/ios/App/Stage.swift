#if DEBUG
import OnsetText
import SwiftUI

/// Opens the app on one screen with invented data, for looking at it: launch with `-stage history`.
/// Nothing here touches the user’s data, the microphone or the clipboard.
enum Stage: String, CaseIterable {
    case history, historyEmpty = "history-empty", historyOff = "history-off"
    case dictating, result, problem
    case notes, notesEmpty = "notes-empty", note, noteTalk = "note-talk", noteWritten = "note-written"
    case modes, vocabulary, settings
    /// Every state of the keyboard’s bar in one long page.
    case bar
    case setup1 = "setup-1", setup2 = "setup-2", setup3 = "setup-3", setup4 = "setup-4", setup5 = "setup-5"

    static var fromLaunch: Stage? {
        UserDefaults.standard.string(forKey: "stage").flatMap(Stage.init)
    }

    func model() -> AppModel {
        let folder = FileManager.default.temporaryDirectory.appending(path: "stage")
        try? FileManager.default.removeItem(at: folder)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let store = UserDefaults(suiteName: "app.onset.dictation.stage")!
        store.removePersistentDomain(forName: "app.onset.dictation.stage")

        let settings = AppSettings(store)
        settings.mode = "clean"
        settings.keepDays = 30
        settings.language = Locale(identifier: "en-US")
        settings.saveHistory = self != .historyOff
        settings.finishedSetup = setupStep == nil
        settings.setupStep = setupStep ?? 0
        if setupStep == nil { store.set(Date(), forKey: "keyboard_seen_with_full_access") }

        let library = Library(
            history: Dictations(folder: folder.appending(path: "History")),
            vocabulary: Vocabulary(file: folder.appending(path: "vocabulary.json")),
            notes: Notes(folder: folder.appending(path: "Notes")))
        if self != .historyEmpty, self != .historyOff { SampleData.dictations().forEach { try? library.save($0) } }
        SampleData.terms.forEach { try? library.save($0) }
        if self != .notesEmpty { SampleData.notes().forEach { try? library.notes.save($0) } }

        let session = StageSession(isTold: [.dictating, .result, .noteTalk, .noteWritten].contains(self))
        let engine = TextEngine(vocabulary: SampleData.terms, smartFormatting: true, language: "en-US")
        var microphone = MicrophoneAccess.notAsked
        let model = AppModel(
            settings: settings, library: library,
            talk: .init(session: session, clean: { engine.clean(heard: $0, mode: $1).text }, copy: { _ in true }),
            speech: .init(
                supported: { ["en-US", "en-GB", "de-DE", "fr-FR", "es-ES"].map(Locale.init) },
                isInstalled: { _ in false },
                install: { _, progress in
                    for step in 0...50 {
                        try await Task.sleep(for: .milliseconds(80))
                        progress(Double(step) / 50)
                    }
                }),
            microphone: .init(access: { microphone }, ask: { microphone = .allowed }))
        model.soundForMeasuring = { ScriptedMicrophone() }
        open(model, session)
        return model
    }

    private var setupStep: Int? {
        switch self {
        case .setup1: 0
        case .setup2: 1
        case .setup3: 2
        case .setup4: 3
        case .setup5: 4
        default: nil
        }
    }

    private func open(_ model: AppModel, _ session: StageSession) {
        switch self {
        case .dictating: model.place = .dictate
        case .result:
            model.dictate()
            model.talk.stop()
        case .noteWritten:
            model.place = .dictate
            model.talk.stop()
        case .problem:
            model.dictate()
            session.fail(.microphoneDenied)
        case .modes: model.place = .modes
        case .vocabulary: model.place = .vocabulary
        case .notes, .notesEmpty: model.place = .notes
        case .note, .noteTalk:
            (model.place, model.notesPath) = (.notes, model.library.notes.all.suffix(1).map(\.id))
            if self == .noteTalk { model.place = .dictate }
        case .settings: model.settingsPath = [.all]
        default: break
        }
    }
}

/// A dictation nobody speaks: invented words and an invented voice.
@Observable
private final class StageSession: Dictating {
    var phase = DictationSession.Phase.idle
    var words = HeardWords()
    var levels: [Float] = []
    var seconds = 0.0
    var isActive = false
    var onWords: ((String) -> Void)?
    var onFinish: ((DictationResult) -> Void)?

    @ObservationIgnored private let isTold: Bool
    @ObservationIgnored private var mode = "clean"
    @ObservationIgnored private var telling: Task<Void, Never>?

    /// With `isTold`, every word is there from the start.
    init(isTold: Bool) { self.isTold = isTold }

    func start(mode: String) {
        self.mode = mode
        (isActive, phase, seconds) = (true, .listening, isTold ? 14 : 0)
        levels = isTold ? (0..<64).map(Self.voice) : []
        words = isTold ? HeardWords(settled: SampleData.settled, open: SampleData.open) : HeardWords()
        telling = Task { await tell() }
    }

    private func tell() async {
        let all = (SampleData.settled + SampleData.open).split(separator: " ").map(String.init)
        for step in 0... {
            try? await Task.sleep(for: .milliseconds(50))
            guard !Task.isCancelled else { return }
            seconds += 0.05
            levels = (levels + [Self.voice(step)]).suffix(64)
            guard !isTold, step % 6 == 0, step / 6 <= all.count else { continue }
            let heard = all.prefix(step / 6)
            let settled = heard.prefix(max(0, heard.count - heard.count % 5 - 2))
            words = HeardWords(
                settled: settled.joined(separator: " ") + (settled.isEmpty ? "" : " "),
                open: heard.dropFirst(settled.count).joined(separator: " "))
        }
    }

    private static func voice(_ step: Int) -> Float {
        let t = Float(step)
        return min(1, abs(sin(t * 0.37)) * 0.5 + abs(sin(t * 0.11 + 1)) * 0.4 * abs(sin(t * 1.9)))
    }

    func stop() {
        guard isActive else { return }
        telling?.cancel()
        let heard = words.text
        let engine = TextEngine(vocabulary: [], smartFormatting: true, language: "en-US")
        (isActive, phase) = (false, .idle)
        onFinish?(DictationResult(heard: heard, text: heard.isEmpty ? "" : engine.clean(heard: heard, mode: mode).text, mode: mode, seconds: seconds))
    }

    func cancel() -> String {
        telling?.cancel()
        (isActive, phase) = (false, .idle)
        return words.text
    }

    func dismiss() {}

    func fail(_ problem: ListeningProblem) {
        telling?.cancel()
        words = HeardWords()
        (isActive, phase) = (false, .failed(problem))
        onFinish?(DictationResult(heard: "", text: "", mode: mode, seconds: 0, problem: problem))
    }
}

/// Invented people, places and messages.
enum SampleData {
    static let settled = "I’ve booked the big van, so we can take everything in one trip. Okay so the plan for Friday is to leave around three, pick up the keys from the front desk, and drive up before the traffic gets bad. Remind me "
    static let open = "to bring the long cable"

    static let terms = [
        Term(id: "1", term: "Priya Raman", heardAs: ["pria raman", "priya rahman"]),
        Term(id: "2", term: "Marlowe Street", heardAs: ["marlow street"]),
        Term(id: "3", term: "Kestrel", heardAs: ["castrol", "kestral"]),
        Term(id: "4", term: "Dr. Osei", heardAs: ["doctor oh say"]),
    ]

    static func notes() -> [Note] {
        let rows: [(days: Int, hour: Int, minute: Int, text: String)] = [
            (0, 9, 12, "Ask the landlord about the hallway light before the weekend."),
            (0, 7, 40, "Things to bring on Friday\nThe long cable, two torches, the folding table.\nKeys are at the front desk."),
            (1, 18, 25, "Idea for the workshop: start with the finished shelf, then show how each joint is cut, so everyone knows what they are building."),
            (3, 12, 5, "Soup for Sunday\nLeeks, potatoes, a little cream.\nBake the bread the evening before, and take the butter out early."),
        ]
        let calendar = Calendar.current
        return rows.map { row in
            let day = calendar.date(byAdding: .day, value: -row.days, to: Date())!
            return Note(created: calendar.date(bySettingHour: row.hour, minute: row.minute, second: 0, of: day)!, text: row.text)
        }
    }

    static func dictations() -> [Dictation] {
        let rows: [(days: Int, hour: Int, minute: Int, seconds: Double, mode: String, delivered: Bool, text: String, heard: String)] = [
            (0, 9, 41, 8, "clean", true, "Hey, are we still on for Saturday? I can bring the folding table and two chairs.",
             "hey um are we still on for saturday I can bring the like folding table and two chairs"),
            (0, 8, 56, 6, "professional", true, "Thanks for the quick turnaround. I’ll read the draft tonight.",
             "thanks for the uh quick turnaround I'll read the draft tonight"),
            (0, 8, 20, 5, "clean", false, "Oat milk, lemons, the good bread, and something for Sunday.",
             "oat milk lemons the good bread and um something for sunday"),
            (1, 17, 5, 4, "casual", true, "running ten late, order me a flat white", "running ten late order me a flat white"),
            (1, 15, 48, 9, "prompt", true, "Rename the export button and add a test for empty files.",
             "can you rename the export button and uh add a test for empty files"),
            (4, 11, 30, 12, "professional", true, "Could you ask Priya Raman whether the Marlowe Street keys are back?",
             "could you ask pria raman whether the marlow street keys are back"),
        ]
        let calendar = Calendar.current
        return rows.map { row in
            let day = calendar.date(byAdding: .day, value: -row.days, to: Date())!
            let date = calendar.date(bySettingHour: row.hour, minute: row.minute, second: 0, of: day)!
            return Dictation(date: date, heard: row.heard, text: row.text, mode: row.mode, seconds: row.seconds,
                             origin: .keyboard, delivered: row.delivered)
        }
    }
}
#endif
