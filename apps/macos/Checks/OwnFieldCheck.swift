#if BEHAVIOR
import InflectCore
import SwiftUI

/// What the user writes on Buddy's card. The desk is the real one, and the dictations are made up.
extension Behavior {
    static func checkWritingOnTheCard() async throws {
        guard deliveryBoard.name != .general else { throw EngineFailure(message: "This check needs a private pasteboard") }
        FloatingPanel.clipboard = deliveryBoard
        defer { FloatingPanel.clipboard = .general }
        let engine = MockEngineClient()
        (engine.settings.helper.talk, engine.settings.helper.writeThreads) = (true, true)
        engine.settings.providers = [ProviderConfig(id: "test", name: "Test", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "test"
        engine.answer = { .answered(id: $0, answer: "About 384,400 km.") }
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: AgendaSample(), shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        func settle(_ ms: Int = 400) async throws { try await Task.sleep(for: .milliseconds(ms)) }
        func expect(_ value: Bool, _ message: String) throws { guard value else { throw EngineFailure(message: message) } }
        func panel() throws -> (FloatingPanel, PillView) {
            guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }) as? FloatingPanel,
                  let view = window.contentView as? PillView else { throw EngineFailure(message: "Missing card") }
            return (window, view)
        }
        func press(_ key: String, _ code: UInt16, in window: NSWindow, _ flags: NSEvent.ModifierFlags = .command) -> Bool {
            NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                             windowNumber: window.windowNumber, context: nil, characters: key, charactersIgnoringModifiers: key,
                             isARepeat: false, keyCode: code).map(window.performKeyEquivalent) ?? false
        }
        func hear() {
            pill.receive(.statusChanged(.recording(.hold)))
            for level in BarPicture.voice { pill.receive(.audioLevel(AudioLevel(rms: level, peak: level))) }
        }
        /// The rest of a dictation. The engine puts the words on the clipboard and presses Command-V.
        func finish(_ words: String, in app: String, _ window: NSWindow?) throws {
            for status in [EngineStatus.transcribing, .polishing, .delivering] { pill.receive(.statusChanged(status)) }
            deliveryBoard.clearContents()
            deliveryBoard.setString(words, forType: .string)
            if let window { try expect(press("v", 9, in: window), "Command-V does nothing in the field") }
            var entry = engine.history(search: "", before: nil, limit: 1)[0]
            (entry.app, entry.status, entry.style) = (AppContext(appName: app), .delivered, nil)
            pill.receive(.dictationFinished(entry))
            pill.receive(.statusChanged(.ready))
        }

        // A draft to a thread.
        let sample = HelperSample(desk: agent.desk)
        sample.now = HelperAgent.now
        sample.send(["event": "state", "servers": [["server": HelperSample.server, "name": "Studio Mac", "state": "connected", "writes": true]]])
        agent.receive(.talk("Tell the login page thread to also run the tests"))
        sample.lists(1)
        agent.refresh()
        try await settle()
        let (window, view) = try panel()
        guard let text = view.subviews.compactMap({ $0 as? DraftField }).first?.documentView as? NSTextView else { throw EngineFailure(message: "Missing draft") }
        let draft = text.string
        try expect(!view.editing && engine.ownFields.isEmpty, "The card took the keyboard by itself")
        try expect(text.accessibilityPerformPress() && view.editing && window.isKeyWindow, "A click did not take the keyboard")
        text.setSelectedRange(NSRange(location: (draft as NSString).length, length: 0))
        try expect(engine.ownFields.last == String(draft.suffix(1)), "The engine does not know where the words go: \(engine.ownFields)")
        text.setSelectedRange(NSRange(location: 0, length: 0))
        try expect(engine.ownFields.last == "", "The start of the text")
        text.setSelectedRange(NSRange(location: (draft as NSString).length, length: 0))

        hear()
        let shown = pill.state
        try expect(shown?.buddy != nil && shown != .talking && view.take == .listening, "The bar took the place of the draft: \(String(describing: shown))")
        try expect(view.button(for: .stop) != nil && view.button(for: .dismiss) == nil && view.accessibilityLabel() == CoreCopy.statusListening, "Nobody sees that it listens")
        try expect(view.editing && window.isKeyWindow, "The dictation took the keyboard away")
        await view.waitForCard()
        try picture(view, "dictating-into-draft")
        // Neither the key that cancels a dictation nor Return belongs to the draft now.
        text.doCommand(by: #selector(NSResponder.cancelOperation(_:)))
        text.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        try expect(view.take == .listening && pill.state == shown && text.string == draft, "A key of the dictation ended the draft")
        try finish(" and the linter", in: CoreCopy.buddyName, window)
        try expect(text.string == draft + " and the linter", "The words are not in the draft: \(text.string)")
        try expect(view.take == nil && view.editing && pill.state == shown && view.button(for: .dismiss) != nil, "The card did not go on after the words came")
        try expect(press("z", 6, in: window) && text.string == draft, "Undo: \(text.string)")
        try expect(press("Z", 6, in: window, [.command, .shift]) && text.string == draft + " and the linter", "Redo: \(text.string)")
        // Cancelled, and nothing changes.
        hear()
        pill.receive(.statusChanged(.ready))
        try expect(view.take == nil && view.editing && text.string == draft + " and the linter", "A cancelled dictation changed the draft")
        try expect(press("a", 0, in: window) && text.selectedRange().length == (text.string as NSString).length, "Select all")
        try expect(engine.ownFields.last == "", "Before a selection stands nothing")
        try expect(press("c", 8, in: window) && deliveryBoard.string(forType: .string) == text.string, "Copy")
        try expect(press("x", 7, in: window) && text.string.isEmpty && press("v", 9, in: window) && text.string == draft + " and the linter", "Cut and paste")
        print("PASS a dictation into the draft of a thread goes in at the cursor, on the card, with the keyboard")

        // Escape in some other app, and a dictation there.
        agent.receive(.escape)
        try await settle(100)
        try expect(pill.state == shown && text.string == draft + " and the linter", "Escape in another app took the draft")
        window.resignKey()
        try expect(!view.editing && engine.ownFields.last == .some(nil), "The engine still sends words to the card")
        agent.receive(.escape)
        hear()
        guard case .listening = pill.state else { throw EngineFailure(message: "A dictation into another app has no bar") }
        try finish("Hello", in: "Notes", nil)
        try expect(pill.state == .inserted(.app("Notes")), "\(String(describing: pill.state))")
        try await settle(DesignTokens.DurationMs.confirmation + 700)
        guard let back = view.subviews.compactMap({ $0 as? DraftField }).first?.documentView as? NSTextView else { throw EngineFailure(message: "The draft did not come back") }
        try expect(pill.state == shown && back.string == draft + " and the linter", "The draft came back without its words")
        print("PASS Escape and a dictation in another app leave the draft and its words alone")

        // The next dictation can begin before the card has faded.
        try expect(back.accessibilityPerformPress() && window.isKeyWindow, "A click did not take the keyboard")
        back.doCommand(by: #selector(NSResponder.cancelOperation(_:)))
        try expect(pill.state == nil && window.isVisible, "Escape in the field did not close the draft")
        try expect(!window.isKeyWindow && !window.canBecomeKey && engine.ownFields.last == .some(nil), "The card keeps the keyboard while it fades")
        hear()
        guard case .listening = pill.state else { throw EngineFailure(message: "The bar did not take the place of a card on its way out") }
        pill.receive(.statusChanged(.ready))
        try await settle()
        print("PASS a draft that closes gives the keyboard back at once")

        // The field after an answer.
        agent.receive(.talk("How far is the Moon?"))
        try await settle()
        func field() throws -> NSTextField {
            guard let field = view.subviews.compactMap({ $0 as? NSTextField }).first else { throw EngineFailure(message: "Missing follow-up field") }
            return field
        }
        try expect(try field().accessibilityPerformPress() && view.editing, "A click did not take the keyboard")
        do {
            let answer = pill.state
            let follow = try field()
            follow.currentEditor()?.insertText("And the")
            hear()
            try expect(pill.state == answer && view.take == .listening, "The bar took the place of the answer")
            await view.waitForCard()
            try picture(view, "dictating-into-follow-up")
            try finish(" Sun,\nplease", in: CoreCopy.buddyName, window)
            try expect(follow.stringValue == "And the Sun, please" && view.editing && engine.questions.count == 1, "\(follow.stringValue) \(engine.questions)")
            agent.receive(.escape)
            try await settle(100)
            try expect(pill.state == answer, "Escape in another app took the words in the field")
            window.resignKey()
            guard let pin = view.button(for: .pin), pin.accessibilityPerformPress() else { throw EngineFailure(message: "Missing pin") }
            hear()
            try finish("Hello", in: "Notes", nil)
            try await settle(DesignTokens.DurationMs.confirmation + 700)
            try expect(pill.state == answer && view.button(for: .pin)?.accessibilityLabel() == CoreCopy.buddyUnpin, "The pinned answer did not come back")
            try expect(try field().stringValue == "And the Sun, please", "The words in the field did not come back")
            guard let send = view.button(for: .send), send.isAccessibilityEnabled(), send.accessibilityPerformPress() else { throw EngineFailure(message: "Cannot send") }
            try await settle()
            // The card kept what was asked before through both dictations.
            let sent = #"{"question":"And the Sun, please","earlier":[{"question":"How far is the Moon?","answer":"About 384,400 km."}]}"#
            try expect(engine.questions.last == sent && (try field().stringValue.isEmpty), "\(engine.questions)")
        }
        // A question without an answer is in the field again, and goes out from there.
        do {
            func send() throws {
                guard let send = view.button(for: .send), send.isAccessibilityEnabled(), send.accessibilityPerformPress() else { throw EngineFailure(message: "Cannot send") }
            }
            let answer = engine.answer
            engine.answer = { .notAnswered(id: $0, why: .tooSlow) }
            try expect(try field().accessibilityPerformPress(), "A click did not take the keyboard")
            try field().currentEditor()?.insertText("And Mars?")
            try send()
            try await settle()
            guard case .alert(let failed) = pill.state else { throw EngineFailure(message: "No card says that it failed") }
            try expect(failed.mark == .failed && (try field().stringValue) == "And Mars?", "\(failed) \(try field().stringValue)")
            await view.waitForCard()
            try picture(view, "asked-again")
            agent.receive(.escape)
            try await settle(100)
            try expect(pill.state == .alert(failed), "Escape in another app took the question")
            engine.answer = answer
            let asked = engine.questions.count
            try send()
            try await settle()
            try expect(engine.questions.count == asked + 1 && engine.questions.last?.hasPrefix(#"{"question":"And Mars?","earlier":["#) == true, "\(engine.questions)")
            try expect(try field().stringValue.isEmpty, "The question stayed in the field after its answer")
        }
        agent.receive(.escape)
        try await settle()
        try expect(pill.isGone, "Escape left an answer without words in its field")
        print("PASS a typed question without an answer is back in the field")
        print("PASS a dictation into the follow-up field, and a pinned answer that comes back after one elsewhere")

        // Two drafts with typed words, a question between them, and the close button.
        func typed() throws -> NSTextView {
            guard let text = view.subviews.compactMap({ $0 as? DraftField }).first?.documentView as? NSTextView else { throw EngineFailure(message: "Missing draft") }
            return text
        }
        for (words, list) in [("one", 3), ("two", 5)] {
            agent.receive(.talk("Tell the login page thread to also run the tests"))
            sample.now = HelperAgent.now
            sample.lists(list)
            agent.refresh()
            try await settle()
            let text = try typed()
            try expect(text.string == draft && text.accessibilityPerformPress(), "The draft \(words) has other words: \(text.string)")
            text.insertText(" " + words, replacementRange: NSRange(location: (text.string as NSString).length, length: 0))
            window.resignKey()
        }
        agent.receive(.talk("How far is the Moon?"))
        try await settle()
        guard case .alert(let answer) = pill.state, answer.mark == .answer else { throw EngineFailure(message: "The question got no card") }
        for words in ["one", "two"] {
            guard let close = view.button(for: .dismiss), close.accessibilityPerformPress() else { throw EngineFailure(message: "Missing close button") }
            try await settle()
            try expect(try typed().string == draft + " " + words, "The draft \(words) came back as \(try typed().string)")
            guard let close = view.button(for: .dismiss), close.accessibilityPerformPress() else { throw EngineFailure(message: "Missing close button") }
            try await settle()
            guard case .alert(let closed) = pill.state else { throw EngineFailure(message: "The close button says nothing") }
            try expect(closed.step == .copy(text: draft + " " + words), "\(closed)")
        }
        await view.waitForCard()
        try picture(view, "closed-draft")
        guard let close = view.button(for: .dismiss), close.accessibilityPerformPress() else { throw EngineFailure(message: "Missing close button") }
        try await settle()
        try expect(pill.isGone, "The card of a closed draft does not close")
        print("PASS two drafts come back with their own words, and the close button offers them to copy")

        try await checkOwnFieldInTheEngine()
    }

    /// The real engine, in a folder of its own.
    private static func checkOwnFieldInTheEngine() async throws {
        let home = FileManager.default.temporaryDirectory.appending(path: "onset-own-field-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: home) }
        let handle = try InflectHandle(dataDir: home.path)
        defer { try? handle.shutdown() }
        handle.ownField(beforeCursor: "s")
        let there = try handle.autoHere().appName
        handle.ownField(beforeCursor: nil)
        let elsewhere = try handle.autoHere().appName
        guard there == CoreCopy.buddyName, elsewhere != CoreCopy.buddyName else {
            throw EngineFailure(message: "The engine sees \(there ?? "nothing") and then \(elsewhere ?? "nothing")")
        }
        print("PASS the engine takes Buddy's field for the app that the words go to")
    }

    private static func picture(_ view: PillView, _ name: String) throws {
        let folder = URL(filePath: FileManager.default.currentDirectoryPath).appending(path: ".build/Checks", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { throw EngineFailure(message: "No picture") }
        view.cacheDisplay(in: view.bounds, to: rep)
        try rep.representation(using: .png, properties: [:])?.write(to: folder.appending(path: name + ".png"))
    }
}
#endif
