#if BEHAVIOR
import InflectCore
import SwiftUI

/// Other apps that use Buddy: the page, and a question that somebody answers. Limits and words are tested in the engine, and
/// the way from an app to the desk by blood/helper/check_mcp.py. The apps and their settings are made up.
extension Behavior {
    static func checkGuests() async throws {
        try await checkGuestsPage()
        try await checkGuestCards()
    }

    private static func checkGuestsPage() async throws {
        let engine = MockEngineClient()
        guard let off = HelperSample.guestsState(on: false, connected: []), let on = HelperSample.guestsState(on: true, connected: ["codex"]) else {
            throw EngineFailure(message: "No made-up home folder")
        }
        engine.helper = off
        let store = Store(engine)
        let panel = NSPanel(contentRect: CGRect(origin: .zero, size: LayoutSize.window),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        let page = NSHostingView(rootView: GuestsGroup().onset(store))
        page.sizingOptions = []
        panel.contentView = page
        panel.orderFrontRegardless()
        defer { panel.orderOut(nil) }
        // Another program that asks for the windows makes SwiftUI name what is on them.
        await Task.detached {
            var windows: CFTypeRef?
            _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
        }.value
        try await Task.sleep(for: .milliseconds(250))
        func visibleWords() -> String {
            elements(page).flatMap { element in
                ["accessibilityLabel", "accessibilityValue"].compactMap { element.value(forKey: $0) as? String }
            }.joined(separator: "\n")
        }
        func shows(_ words: [String], _ when: String) throws {
            for word in words where !visibleWords().contains(word) { throw EngineFailure(message: "\(when): missing \(word) in\n\(visibleWords())") }
        }
        func clickControl(_ name: String) async throws {
            guard let control = elements(page).first(where: { $0.value(forKey: "accessibilityIdentifier") as? String == name }),
                  let frame = control.value(forKey: "accessibilityFrame") as? CGRect, !frame.isEmpty else {
                throw EngineFailure(message: "Missing \(name) in\n\(visibleWords())")
            }
            click(panel.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY)), in: panel)
            try await Task.sleep(for: .milliseconds(250))
        }
        try shows([SettingMeta.label("helper.serves"), SettingMeta.label("helper.serves_day"), "Claude Code", "Codex", "Copy settings"], "Other apps, off")
        // Off, nobody can connect, and the day has no switch of its own.
        try await clickControl("helper.serves.claude_code")
        try await clickControl("helper.serves_day")
        try expect(engine.helperRequests.isEmpty && !store.settings.helper.servesDay, "\(engine.helperRequests)")
        try await clickControl("helper.serves")
        try expect(store.settings.helper.serves, "The switch did nothing")
        engine.helper = on
        store.reload()
        try await clickControl("helper.serves_day")
        try expect(store.settings.helper.servesDay, "The switch for the day did nothing")
        try await clickControl("helper.serves.claude_code")
        try expect(engine.helperRequests.contains { if case .connectGuest("claude_code") = $0 { true } else { false } }, "\(engine.helperRequests)")
        try shows(["Sessions that start from now on can use Buddy."], "Codex is connected")
        try await clickControl("helper.serves.copy")
        let copied = deliveryBoard.string(forType: .string) ?? ""
        let settings = try JSONSerialization.jsonObject(with: Data(copied.utf8)) as? [String: [String: [String: Any]]]
        let entry = settings?["mcpServers"]?["onset-buddy"]
        try expect((entry?["command"] as? String)?.hasSuffix("/buddy-apps/onset-helper") == true && (entry?["args"] as? [String])?.first == "mcp", copied)
        print("PASS other apps: off until the switch, a row each for Claude Code and Codex, and settings to copy for any other")
    }

    private static func checkGuestCards() async throws {
        let engine = MockEngineClient()
        (engine.settings.helper.talk, engine.settings.helper.serves) = (true, true)
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agenda = AgendaSample()
        agenda.answers = [.reminders: .granted]
        let agent = HelperAgent(engine: engine, pill: pill, agenda: agenda, shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        agent.isAway = { false }
        var told: [[String: Any]] = [], opened: [URL] = []
        agent.sent = { bytes in
            var bytes = Data(bytes)
            while bytes.count >= 4 {
                let length = bytes.prefix(4).enumerated().reduce(0) { $0 + Int($1.element) << (8 * $1.offset) }
                if let frame = try? JSONSerialization.jsonObject(with: Data(bytes.dropFirst(4).prefix(length))) as? [String: Any] { told.append(frame) }
                bytes = Data(bytes.dropFirst(4 + length))
            }
        }
        agent.openPage = { opened.append($0) }
        agent.start()
        // The switch, with settings that are made up.
        guard HelperSample.apart({ _ in agent.desk.lookAtGuests(program: "/usr/bin/true", on: true, now: HelperAgent.now) }) != nil else { throw EngineFailure(message: "No made-up home folder") }

        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }
        var view: PillView? { NSApp.windows.lazy.compactMap { $0.isVisible ? $0.contentView as? PillView : nil }.first }
        func settle(_ ms: Int = 700) async throws { try await Task.sleep(for: .milliseconds(ms)) }
        var last = 0
        func call(_ tool: String, _ input: [String: Any]) async throws {
            last += 1
            let body = try JSONSerialization.data(withJSONObject: HelperSample.call(last, tool, input))
            agent.receive(withUnsafeBytes(of: UInt32(body.count).littleEndian) { Data($0) } + body)
            try await settle()
            await view?.waitForCard()
        }
        /// The one reply to the last call. Nil while there is none.
        func reply() throws -> [String: Any]? {
            let all = told.filter { $0["do"] as? String == "reply" && $0["id"] as? Int == last }
            try expect(all.count < 2, "\(all)")
            return all.first?["reply"] as? [String: Any]
        }

        // A click on an option is the answer. The card never takes the keyboard by itself.
        try await call("ask_user", ["question": "Deploy now?", "options": ["Yes, deploy", "Not today"]])
        try expect(card?.mark == .waiting && card?.what == "From claude-code" && (try reply()) == nil, "\(String(describing: card))")
        try expect(view?.window?.isKeyWindow == false, "The question took the keyboard")
        try press("Not today")
        try await settle()
        try expect(try reply()?["answer"] as? String == "Not today" && card == nil, "\(told) \(String(describing: card))")

        // The close button is no answer.
        try await call("ask_user", ["question": "And now?"])
        try press(CoreCopy.updateClose)
        try await settle()
        try expect(try reply()?["answer"] is NSNull && card == nil, "\(told)")

        // Words after the talk key are for the app that asked, and Buddy does nothing with them.
        try await call("ask_user", ["question": "What should it be called?"])
        agent.receive(.talkStarted)
        agent.receive(.talk("Remind me at five"))
        try await settle()
        try expect(try reply()?["answer"] as? String == "Remind me at five" && card?.title == "Told claude-code" && agenda.items.reminders.isEmpty, "\(told) \(String(describing: card))")
        agent.desk.opened()

        // Only a click opens the page of a card.
        try await call("tell_user", ["title": "The build is done", "link": "https://example.com/run/7"])
        try expect(card?.title == "The build is done" && card?.button == "Open example.com" && opened.isEmpty, "\(String(describing: card))")
        try press("Open example.com")
        try await settle()
        try expect(opened.map(\.absoluteString) == ["https://example.com/run/7"] && card == nil, "\(opened)")

        // A reminder is there at once, and Undo takes it out again.
        let when = Date.now.addingTimeInterval(7200).formatted(.iso8601)
        try await call("add_reminder", ["title": "Call Anna", "when": when])
        try expect(agenda.items.reminders.map(\.title) == ["Call Anna"] && card?.title == "Call Anna" && (try reply()?["is_error"] as? Bool) == false, "\(told) \(String(describing: card))")
        try press(CoreCopy.undo)
        try await settle()
        try expect(agenda.items.reminders.isEmpty && card?.mark == .finished, "\(agenda.items.reminders) \(String(describing: card))")
        agent.receive(.escape)
        try await settle()
        try expect(card == nil, "\(String(describing: card))")

        // An app is no reason for macOS to ask the user.
        agenda.answers = [:]
        try await call("add_reminder", ["title": "Call Kim", "when": when])
        try expect(agenda.asked.isEmpty && agenda.items.reminders.isEmpty && (try reply()?["is_error"] as? Bool) == true, "\(agenda.asked) \(told)")
        // The checks after this one look for their own card.
        agent.receive(.escape)
        for _ in 0..<50 where !pill.isGone { try await settle(100) }
        try expect(pill.isGone, "\(String(describing: pill.state))")
        print("PASS a question of another app: a click, the close button and spoken words, a page only by a click, and a reminder with Undo")
    }
}
#endif
