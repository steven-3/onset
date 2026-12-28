#if BEHAVIOR
import InflectCore
import SwiftUI

/// The card of the live chat. The desk is the real one. What the engine says of the microphone is made up, and so is the
/// service. `blood/compare/engine/tests/chat.rs` has the other half: the taps, the microphone and the words.
extension Behavior {
    static func checkChat() async throws {
        guard deliveryBoard.name != .general else { throw EngineFailure(message: "This check needs a private pasteboard") }
        let engine = MockEngineClient()
        engine.settings.helper.talk = true
        engine.settings.providers = [ProviderConfig(id: "test", name: "Test", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "test"
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: AgendaSample(), shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        func settle(_ ms: Int = 400) async throws { try await Task.sleep(for: .milliseconds(ms)) }
        func expect(_ value: Bool, _ message: String) throws { guard value else { throw EngineFailure(message: message) } }
        func tell(_ event: EngineEvent) {
            agent.receive(event)
            pill.receive(event)
        }
        func begin() async throws -> PillView {
            tell(.chatStarted)
            tell(.statusChanged(.recording(.handsFree)))
            try await settle()
            guard let view = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView })?.contentView as? PillView else {
                throw EngineFailure(message: "No card says that Buddy listens")
            }
            return view
        }
        func field(_ view: PillView) throws -> NSTextField {
            guard let field = view.subviews.compactMap({ $0 as? NSTextField }).first else { throw EngineFailure(message: "The chat has no field") }
            return field
        }
        func listens(_ view: PillView, _ moment: String) throws {
            try expect(view.accessibilityLabel()?.hasPrefix(CoreCopy.statusListening) == true && pill.buddy?.0 == .listening,
                       "\(moment): nothing says that the microphone is on: \(view.accessibilityLabel() ?? "")")
            _ = try field(view)
        }
        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }

        var view = try await begin()
        try listens(view, "At the start")
        try expect(card?.line.contains(engine.settings.helper.talkShortcut.display) == true, "The card does not say how to end the chat")
        try expect(view.window?.isKeyWindow == false, "The chat took the keyboard")
        tell(.audioLevel(AudioLevel(rms: 0.2, peak: 0.3)))
        tell(.partialText("What is the capital"))
        try expect(field(view).placeholderAttributedString?.string == "What is the capital",
                   "What Buddy hears is not on the card")
        try expect(field(view).stringValue.isEmpty, "What was said is in the field as if it was typed")

        // The second question comes while the first one is answered.
        engine.answer = { id in
            try? await Task.sleep(for: .milliseconds(700))
            return .answered(id: id, answer: "Paris.")
        }
        tell(.partialText(""))
        agent.receive(.talk("What is the capital of France?"))
        agent.receive(.talk("And of Spain?"))
        try await settle(300)
        try expect(engine.questions == ["What is the capital of France?"], "Two questions at once: \(engine.questions)")
        try listens(view, "While he thinks")
        try await settle(800)
        try expect(card?.line == "Paris." && engine.questions.count == 1, "The first answer was not there to be read")
        try listens(view, "With an answer")
        engine.answer = { .answered(id: $0, answer: "Madrid.") }
        try await settle(4_000)
        try expect(engine.questions.count == 2 && engine.questions[1].contains("And of Spain?") && engine.questions[1].contains("Paris."), "\(engine.questions)")
        try expect(card?.line == "Madrid.", "\(String(describing: card))")

        // Typing goes the same way, and what is said meanwhile takes nothing out of the field.
        let signs = engine.signsOfLife
        try expect(field(view).accessibilityPerformPress(), "The field takes no click")
        try field(view).currentEditor()?.insertText("And of Italy?")
        try expect(engine.signsOfLife > signs, "The engine does not hear that the user types")
        engine.answer = { .answered(id: $0, answer: "Lima.") }
        agent.receive(.talk("And of Peru?"))
        try await settle()
        try expect(field(view).stringValue == "And of Italy?" && engine.questions.last?.contains("And of Peru?") == true, "Spoken words took the typed ones")
        guard let send = view.button(for: .send), send.accessibilityPerformPress() else { throw EngineFailure(message: "Cannot send in a chat") }
        try await settle(4_300)
        try expect(engine.questions.count == 4 && engine.questions[3].contains(#""question":"And of Italy?""#), "\(engine.questions)")
        try listens(view, "After typing")

        try expect(view.editing, "The field gave the keyboard away between two questions")

        // Copy leaves the card, and the pin has nothing to hold.
        try expect(view.button(for: .copyAnswer)?.accessibilityPerformPress() == true, "An answer in a chat has no Copy")
        try await settle(100)
        try expect(deliveryBoard.string(forType: .string) == "Lima." && card?.line == "Lima.", "Copy took the card of the chat")
        try expect(view.button(for: .pin) == nil, "A chat has a pin")

        // The end that the user wanted leaves the answer to be read.
        tell(.chatEnded(answersTheRest: true))
        tell(.statusChanged(.ready))
        try await settle()
        try expect(card?.line == "Lima." && view.accessibilityLabel()?.hasPrefix(CoreCopy.statusListening) == false && pill.buddy?.0 != .listening,
                   "The card still says that Buddy listens")
        try expect(!view.editing && view.window?.isKeyWindow == false, "The card keeps the keyboard after the chat")
        try expect(engine.cancelled == 0, "The app ended a chat that had ended")
        try press(CoreCopy.updateClose)
        try await settle()

        // The close button and a Mac that goes to sleep end it at once, and the card with it.
        for isAsleep in [false, true] {
            view = try await begin()
            let before = engine.cancelled
            if isAsleep { NSWorkspace.shared.notificationCenter.post(name: NSWorkspace.willSleepNotification, object: nil) } else { try press(CoreCopy.updateClose) }
            try await settle()
            try expect(engine.cancelled == before + 1 && card == nil && pill.isGone, "It goes on after \(isAsleep ? "sleep" : "the close button")")
            tell(.chatEnded(answersTheRest: false))
        }
        NSWorkspace.shared.notificationCenter.post(name: NSWorkspace.willSleepNotification, object: nil)
        try await settle(100)
        try expect(engine.cancelled == 2, "Sleep cancels although no chat is open")

        // What is typed outlives a chat that breaks off, and the user reads why.
        view = try await begin()
        _ = try field(view).accessibilityPerformPress()
        try field(view).currentEditor()?.insertText("Half a question")
        tell(.chatEnded(answersTheRest: false))
        tell(.statusChanged(.ready))
        try await settle()
        try expect(field(view).stringValue == "Half a question", "Typed words went with the chat")
        try expect(view.button(for: .dismiss)?.accessibilityPerformPress() == true, "The card has no close button")
        try await settle()
        view = try await begin()
        // Trouble of something else, such as a download, ends no chat, and the microphone stays on.
        tell(.error("Made-up download"))
        try await settle()
        try expect(pill.state?.message.contains("Made-up download") == true, "\(String(describing: pill.state))")
        try listens(view, "With trouble of something else")
        for _ in 0..<150 where card == nil { try await settle(100) }
        try listens(view, "After trouble of something else")
        tell(.error("Made-up trouble"))
        tell(.chatEnded(answersTheRest: false))
        tell(.statusChanged(.ready))
        try await settle()
        try expect(pill.state?.message.contains("Made-up trouble") == true && pill.buddy?.0 != .listening, "\(String(describing: pill.state))")
        for _ in 0..<150 where !pill.isGone { try await settle(100) }
        try expect(pill.isGone, "The message about the trouble stays")
        print("PASS live chat: the card says that Buddy listens, words wait their turn, typing beside it, Copy, and each end in the app")
    }
}
#endif
