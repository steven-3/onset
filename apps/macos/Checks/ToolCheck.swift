#if BEHAVIOR
import InflectCore
import SwiftUI

/// Buddy asks before he uses a tool that may change something. The service and the tool are made up.
extension Behavior {
    static func checkToolOffer() async throws {
        let engine = MockEngineClient()
        engine.settings.helper.talk = true
        engine.settings.providers = [ProviderConfig(id: "made-up", name: "Made-up", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "made-up"
        engine.answer = { .answered(id: $0, answer: "Your seat is booked.") }
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: AgendaSample(), shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        agent.start()
        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }
        var view: PillView? { NSApp.windows.lazy.compactMap { $0.isVisible ? $0.contentView as? PillView : nil }.first }
        func settle(_ ms: Int = 500) async throws { try await Task.sleep(for: .milliseconds(ms)) }
        func say(_ words: String) async throws {
            agent.receive(.talk(words))
            try await settle()
            await view?.waitForCard()
        }
        /// The next question makes the service ask for this.
        func offer(_ number: UInt64, to city: String) async throws {
            engine.toolOffer = FfiToolOffer(number: number, server: "My flights", tool: "Book a seat",
                                            inputs: [.init(name: "To", value: city), .init(name: "Adults", value: "2")])
            try await say("Book the flight to \(city)")
        }

        // The card has all that would go out, and nothing has gone out.
        try await offer(1, to: "Lisbon")
        try expect(card?.title == "Can I use My flights?" && card?.line.contains("Book a seat") == true && card?.button == "Allow once", "\(String(describing: card))")
        try expect(card?.rows.map(\.title) == ["Lisbon", "2"] && engine.allowedTools.isEmpty, "\(String(describing: card))")

        // Words are no click, and neither is the return key.
        try await say("Yes, do it")
        try expect(engine.allowedTools.isEmpty && card?.step == .useTool(number: 1) && card?.rows.count == 2, "\(String(describing: card))")
        guard let window = view?.window, let button = view?.button(for: .step(.useTool(number: 1))) else { throw EngineFailure(message: "No button to allow the tool") }
        let key = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                                   context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36)!
        window.sendEvent(key)
        try await settle(200)
        try expect(engine.allowedTools.isEmpty && card?.step == .useTool(number: 1), "The return key allowed a tool")

        // Two clicks in a row are one yes, for just this number.
        let center = button.convert(CGPoint(x: button.bounds.midX, y: button.bounds.midY), to: nil)
        click(center, in: window)
        click(center, in: window)
        pill.onAlertAction?(.step(.useTool(number: 1)))
        try await settle()
        try expect(engine.allowedTools == [1] && card?.line == "Your seat is booked." && card?.button == CoreCopy.copy, "\(engine.allowedTools) \(String(describing: card))")

        // After Escape, the close button or another question a click that comes late does nothing.
        for (number, end) in [(UInt64(2), "escape"), (3, "close"), (4, "question")] {
            try await offer(number, to: "Rome")
            try expect(card?.step == .useTool(number: number), "\(end) \(String(describing: card))")
            switch end {
            case "escape": agent.receive(.escape)
            case "close": try press(CoreCopy.updateClose)
            default:
                engine.toolOffer = nil
                try await say("How far is the moon?")
            }
            pill.onAlertAction?(.step(.useTool(number: number)))
            try await settle()
            try expect(engine.allowedTools == [1] && card?.step != .useTool(number: number), "\(end) \(engine.allowedTools)")
            engine.toolOffer = nil
        }
        // An old click is none for a card with another input.
        try await offer(5, to: "Oslo")
        pill.onAlertAction?(.step(.useTool(number: 4)))
        try await settle(200)
        try expect(engine.allowedTools == [1] && card?.step == .useTool(number: 5), "\(engine.allowedTools)")
        engine.toolOffer = nil
        agent.receive(.escape)
        try await settle()
        print("PASS a tool that may change something: all of its input on the card, one real click, and nothing after Escape, closing or another question")
    }
}
#endif
