#if BEHAVIOR
import EventKit
import InflectCore
import SwiftUI

/// Talking to Onset. The screen, the reminders and the service are made up here: nothing looks at the
/// screen of this Mac, writes into its reminders or asks a real service.
extension Behavior {
    static func checkTalk() async throws {
        func settle(_ ms: Int = 700) async throws { try await Task.sleep(for: .milliseconds(ms)) }
        let engine = MockEngineClient(), sample = AgendaSample(), shots = ScreenshotSample()
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: sample, shots: shots)
        defer { agent.stop() }
        agent.start()
        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }
        func say(_ words: String) { agent.receive(.talk(words)) }

        say("take a screenshot")
        try await settle()
        precondition(shots.taken.isEmpty && card == nil, "it listened while it is off")
        engine.settings.helper.talk = true
        agent.settingsChanged()

        // The bar says whom the words are for, and the picture waits until it is gone.
        pill.receive(.talkStarted)
        pill.receive(.statusChanged(.recording(.hold)))
        precondition(pill.state == .listening(.hold, CoreCopy.talkToOnset), "\(String(describing: pill.state))")
        pill.receive(.statusChanged(.ready))
        say("Take a screenshot of this window, please.")
        precondition(shots.taken.isEmpty, "the bar is in the picture")
        try await settle()
        precondition(shots.taken.count == 1 && shots.taken[0].0 == .window && !shots.taken[0].copies)
        precondition(card?.step == .reveal(path: "/made-up/Screenshot.png") && card?.button == CoreCopy.helperShow, "\(String(describing: card))")
        pill.receive(.statusChanged(.recording(.hold)))
        guard case .listening(_, let mode) = pill.state, mode != CoreCopy.talkToOnset else { throw EngineFailure(message: "A dictation is shown as talking to Onset") }
        pill.receive(.statusChanged(.ready))
        try await settle()

        // macOS is asked at the first reminder, and Undo takes out that one alone.
        sample.items.reminders = [AgendaSample.reminder("9:00", "Made-up reminder")]
        precondition(sample.asked.isEmpty)
        say("Remind me in 20 minutes to call the bank")
        try await settle()
        precondition(sample.asked == [.reminders] && sample.items.reminders.map(\.title) == ["Made-up reminder", "Call the bank"])
        precondition(card?.title == "Call the bank", "\(String(describing: card))")
        try press(CoreCopy.undo)
        try await settle()
        precondition(sample.items.reminders.map(\.title) == ["Made-up reminder"] && card != nil)
        agent.receive(.escape)
        try await settle()
        precondition(card == nil, "Escape left the card")
        sample.answers[.reminders] = .refused
        say("Remind me to call the bank")
        try await settle()
        precondition(card?.step == .allowReminders && sample.items.reminders.count == 1)

        // A question goes out only once a service may answer, and Copy gives the answer.
        engine.answer = { .answered(id: $0, answer: "About **384,000** km.") }
        say("How far is the moon?")
        try await settle()
        precondition(engine.questions.isEmpty && card?.step == .settings, "\(engine.questions)")
        var opened = 0
        agent.openSettings = { opened += 1 }
        try press(card!.button)
        try await settle()
        precondition(opened == 1 && card == nil)
        engine.settings.providers = [ProviderConfig(id: "made-up", name: "Made-up", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "made-up"
        agent.settingsChanged()
        say("How far is the moon?")
        try await settle()
        precondition(engine.questions == ["How far is the moon?"] && card?.line == "About 384,000 km.", "\(String(describing: card))")
        try press(CoreCopy.copy)
        try await settle(100)
        precondition(deliveryBoard.string(forType: .string) == "About 384,000 km." && pill.state?.completed == true)
        try await settle(2500)

        // An answer that comes after Escape is not shown.
        engine.answer = { id in
            try? await Task.sleep(for: .milliseconds(900))
            return .answered(id: id, answer: "Late")
        }
        say("How far is the moon?")
        try await settle()
        precondition(card?.mark == .asking && card?.button == "")
        agent.receive(.escape)
        try await settle(1200)
        precondition(card == nil, "\(String(describing: card))")

        // The words that are there show before the rest, without Copy.
        engine.answerParts = ["About **384", "About **384,000**"]
        say("How far is the moon?")
        try await settle()
        precondition(card?.mark == .answer && card?.line == "About 384,000" && card?.button == "", "\(String(describing: card))")
        agent.receive(.escape)
        try await settle(1200)
        precondition(card == nil, "\(String(describing: card))")

        // The reminder as EventKit gets it, on no list.
        let store = EKEventStore(), due = Date(ms: AgendaSample.time(0, "15:30"))
        let timed = EventKitAgenda.made("Call", due: due, wholeDay: false, in: store)
        precondition(EventKitAgenda.record(timed).map { $0.title == "Call" && $0.due == due.ms && !$0.wholeDay } == true && timed.alarms?.first?.absoluteDate == due)
        let day = EventKitAgenda.made("Call", due: due, wholeDay: true, in: store)
        precondition(EventKitAgenda.record(day)?.wholeDay == true && day.alarms?.isEmpty != false)

        // Files are named and placed as macOS does it, and none is written over.
        let folder = FileManager.default.temporaryDirectory.appending(path: "onset-shots-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let name = "onset-shots-\(UUID().uuidString)", chosen = UserDefaults(suiteName: name)!
        defer {
            try? FileManager.default.removeItem(at: folder)
            chosen.removePersistentDomain(forName: name)
        }
        chosen.set(folder.path, forKey: "location")
        chosen.set("jpg", forKey: "type")
        let first = SystemScreenshots.file(settings: chosen, at: due)
        precondition(first.deletingLastPathComponent().path == folder.path && first.pathExtension == "jpg" && !first.lastPathComponent.contains(":")
                     && first.lastPathComponent.hasPrefix("Screenshot 2025-12-2"), first.path)
        try Data().write(to: first)
        precondition(SystemScreenshots.file(settings: chosen, at: due).lastPathComponent.hasSuffix(" (2).jpg"))
        chosen.set("/no/such/folder", forKey: "location")
        precondition(SystemScreenshots.file(settings: chosen, at: due).deletingLastPathComponent().lastPathComponent == "Desktop")
        func window(_ number: Int, _ app: pid_t, layer: Int = 0, side: CGFloat = 400) -> [CFString: Any] {
            [kCGWindowNumber: number, kCGWindowOwnerPID: app, kCGWindowLayer: layer, kCGWindowAlpha: 1.0,
             kCGWindowBounds: CGRect(x: 0, y: 0, width: side, height: side).dictionaryRepresentation]
        }
        let windows = [window(1, 7, layer: 25), window(2, 8), window(3, 7, side: 1), window(4, 7), window(5, 7)]
        precondition(SystemScreenshots.window(of: 7, in: windows) == 4 && SystemScreenshots.window(of: 9, in: windows) == nil)
        print("PASS talking to Onset: off by default, screenshots, reminders with Undo, questions only with a service, answers that grow, Escape")
    }
}
#endif
