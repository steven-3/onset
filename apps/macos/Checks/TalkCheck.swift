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
        let agent = HelperAgent(engine: engine, pill: pill, agenda: sample, shots: shots, apps: AppSample())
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
        precondition(pill.state == .talking && pill.state?.message.contains(CoreCopy.talkToOnset) == true)
        pill.receive(.statusChanged(.transcribing))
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
        precondition(engine.questions.count == 1 && engine.questions[0].contains("How far is the moon?") && card?.line == "About 384,000 km.", "\(String(describing: card))")
        try press(CoreCopy.copy)
        try await settle(100)
        precondition(deliveryBoard.string(forType: .string) == "About 384,000 km." && pill.state?.completed == true)
        try await settle(2500)

        // A question about the window asks once. One click allows it, and the same question goes out.
        say("What does this mean?")
        try await settle()
        precondition(engine.questions.count == 1 && card?.step == .seeWindow(words: "What does this mean?"), "\(engine.questions) \(String(describing: card))")
        try press(card!.button)
        try await settle()
        precondition(engine.settings.helper.readWindow && engine.questions.count == 2 && engine.questions[1].contains("What does this mean?") && card?.mark == .answer, "\(engine.questions)")
        agent.receive(.escape)
        try await settle(300)

        // The rules take it for a question, and the service says what to do. Nobody sees its line.
        engine.answer = { .answered(id: $0, answer: "DO_THIS: Set a timer for 10 minutes called pasta") }
        say("The pasta needs to come out in ten")
        try await settle()
        precondition(card?.mark == .timer && !card!.title.contains("DO_THIS") && engine.questions.count == 3, "\(String(describing: card)) \(engine.questions)")
        engine.answer = { .answered(id: $0, answer: "Yes, **ten** minutes.") }
        agent.receive(.escape)
        say("Stop the timer")
        try await settle()
        // What was said before goes along, also after its card is gone.
        agent.receive(.escape)
        try await settle(300)
        say("Is that enough?")
        try await settle()
        precondition(engine.questions.last!.contains("The pasta needs to come out in ten"), "\(engine.questions)")
        agent.receive(.escape)
        try await settle(300)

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

        try await checkConversation()
        try await checkSources()
        try await checkShown()
        checkBuddyLife()
        try await checkBuddyControls()
        try await checkWritingOnTheCard()
        try await checkChat()
        try await checkTimers()
        try await checkEvents()
        try await checkOpening()
        try await checkPullingUp()
        try await checkDaily()

        // The reminder as EventKit gets it, on no list.
        let store = EKEventStore(), due = Date(ms: AgendaSample.time(0, "15:30"))
        let timed = EventKitAgenda.made("Call", due: due, wholeDay: false, in: store)
        precondition(EventKitAgenda.record(timed).map { $0.title == "Call" && $0.due == due.ms && !$0.wholeDay } == true && timed.alarms?.first?.absoluteDate == due)
        let day = EventKitAgenda.made("Call", due: due, wholeDay: true, in: store)
        precondition(EventKitAgenda.record(day)?.wholeDay == true && day.alarms?.isEmpty != false)

        // The event as EventKit gets it, in no calendar.
        let hour = EventKitAgenda.madeEvent("Lunch", start: due, end: due.addingTimeInterval(3600), wholeDay: false, in: store)
        precondition(hour.title == "Lunch" && hour.startDate == due && hour.endDate == due.addingTimeInterval(3600) && !hour.isAllDay)
        let midnight = Calendar.current.startOfDay(for: due)
        let whole = EventKitAgenda.madeEvent("Fair", start: midnight, end: midnight.addingTimeInterval(86_400), wholeDay: true, in: store)
        precondition(whole.isAllDay && Calendar.current.isDate(whole.startDate, inSameDayAs: midnight) && Calendar.current.isDate(whole.endDate, inSameDayAs: midnight))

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

    /// Says where, also in the optimized build that runs the checks.
    static func expect(_ value: Bool, _ found: String = "", file: String = #file, line: Int = #line) throws {
        guard value else { throw EngineFailure(message: "\((file as NSString).lastPathComponent):\(line) \(found)") }
    }

    /// The rules of the timers are tested in the engine. This is the sound, the settings, a new start and the buttons.
    private static func checkTimers() async throws {
        func settle(_ ms: Int = 500) async throws { try await Task.sleep(for: .milliseconds(ms)) }
        let engine = MockEngineClient()
        engine.settings.helper.talk = true
        var rung = 0, locked = false
        func start() -> (HelperAgent, RecordingPill) {
            let pill = RecordingPill(engine: engine, chooseModel: {})
            let agent = HelperAgent(engine: engine, pill: pill, agenda: AgendaSample(), shots: ScreenshotSample(), apps: AppSample())
            agent.ring = { rung += 1 }
            agent.isAway = { locked }
            agent.start()
            return (agent, pill)
        }
        func card(_ pill: RecordingPill) -> HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }

        var (agent, pill) = start()
        agent.receive(.talk("Set a tea timer for 3 seconds"))
        try await settle()
        try expect(card(pill)?.mark == .timer && card(pill)?.title == "Tea timer" && card(pill)?.what == "for 3 seconds", "\(String(describing: card(pill)))")
        try expect(engine.helperTimers.map(\.name) == ["Tea timer"] && rung == 0)
        // Onset starts again before it is over.
        agent.receive(.escape)
        agent.stop()
        for _ in 0..<75 where !pill.isGone { try await settle(20) }
        try expect(pill.isGone)
        (agent, pill) = start()
        try await settle()
        try expect(card(pill) == nil && rung == 0)
        try await settle(2200)
        try expect(card(pill)?.title == "Tea timer" && card(pill)?.what == "time is up" && rung == 1, "\(String(describing: card(pill))) \(rung)")
        try press(CoreCopy.agendaDone)
        try await settle()
        try expect(card(pill) == nil && engine.helperTimers.isEmpty)

        // While the Mac is locked it rings, and the card comes when somebody is back.
        locked = true
        agent.receive(.talk("Set a timer for 1 second"))
        try await settle(1500)
        try expect(card(pill)?.what != "time is up" && rung == 2, "\(String(describing: card(pill))) \(rung)")
        locked = false
        agent.refresh()
        try await settle()
        try expect(card(pill)?.what == "time is up", "\(String(describing: card(pill)))")
        try press(CoreCopy.agendaDone)

        // Without sounds only the card tells, and Undo takes a new one back.
        engine.settings.sounds = false
        agent.settingsChanged()
        agent.receive(.talk("Set a timer for 1 second"))
        try await settle(1500)
        try expect(card(pill)?.what == "time is up" && rung == 2, "\(String(describing: card(pill))) \(rung)")
        try press(CoreCopy.agendaDone)
        agent.receive(.talk("Set a timer for 10 minutes"))
        try await settle()
        try expect(engine.helperTimers.count == 1 && card(pill)?.button == CoreCopy.undo)
        try press(CoreCopy.undo)
        try await settle()
        try expect(engine.helperTimers.isEmpty && card(pill)?.mark == .finished)
        agent.receive(.escape)
        agent.stop()
        try await settle()
        print("PASS timers: set by voice, there after a new start, one sound, also while locked, silent without sounds, Done and Undo")
    }

    /// The words are tested in the engine. This is the calendar it goes into, and that macOS is asked for nothing.
    private static func checkEvents() async throws {
        func settle(_ ms: Int = 500) async throws { try await Task.sleep(for: .milliseconds(ms)) }
        let engine = MockEngineClient(), sample = AgendaSample()
        engine.settings.helper.talk = true
        sample.items.events = [AgendaSample.event(0, "10:30", "Made-up event")]
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: sample, shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        agent.start()
        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }
        let words = "Put lunch with Ada on my calendar tomorrow at 1"
        agent.receive(.talk(words))
        try await settle()
        try expect(card?.mark == .hint && card?.step == .settings && sample.items.events.count == 1, "\(String(describing: card))")
        engine.settings.helper.calendar = true
        agent.settingsChanged()
        agent.receive(.talk(words))
        try await settle()
        try expect(card?.mark == .failed && card?.step == .settings && sample.asked.isEmpty && sample.items.events.count == 1, "\(String(describing: card))")
        sample.answers[.calendar] = .granted
        agent.receive(.talk(words))
        try await settle()
        try expect(sample.items.events.map(\.title) == ["Made-up event", "Lunch with Ada"], "\(sample.items.events)")
        let added = sample.items.events[1]
        // Until three it is still the night before, and "tomorrow" is after sleeping: NIGHT_ENDS in ask/when.blood.
        let start = Date(ms: added.start), isNight = Calendar.current.component(.hour, from: Date()) < 3
        try expect(added.end - added.start == 3_600_000 && Calendar.current.component(.hour, from: Date(ms: added.start)) == 13
                     && (isNight ? Calendar.current.isDateInToday(start) : Calendar.current.isDateInTomorrow(start)))
        try expect(card?.mark == .event && card?.title == "Lunch with Ada", "\(String(describing: card))")
        try press(CoreCopy.undo)
        try await settle()
        try expect(sample.items.events.map(\.title) == ["Made-up event"] && card?.mark == .finished)
        agent.receive(.escape)
        try await settle()
        print("PASS events: only with the calendar on and allowed, added with one hour, taken back alone")
    }

    /// The words are tested in the engine. No app and no page of this Mac opens here.
    private static func checkOpening() async throws {
        func settle(_ ms: Int = 500) async throws { try await Task.sleep(for: .milliseconds(ms)) }
        let engine = MockEngineClient(), apps = AppSample()
        engine.settings.helper.talk = true
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: AgendaSample(), shots: ScreenshotSample(), apps: apps)
        defer { agent.stop() }
        var pages: [String] = []
        agent.openPage = { pages.append($0.absoluteString) }
        agent.start()
        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }
        agent.receive(.talk("Open Spotify"))
        try await settle()
        try expect(apps.opened == ["/made-up/Spotify.app"] && card == nil, "\(apps.opened) \(String(describing: card))")
        agent.receive(.talk("Open github.com"))
        try await settle()
        try expect(pages == ["https://github.com"] && card == nil, "\(pages)")
        agent.receive(.talk("Ask Duet to plan my trip"))
        try await settle()
        try expect(pages.last == "https://claude.ai/duet" && deliveryBoard.string(forType: .string) == "Plan my trip" && card?.title == "Paste it into Claude Duet", "\(pages) \(String(describing: card))")
        agent.receive(.escape)
        try await settle()
        agent.receive(.talk("Open Google"))
        try await settle()
        try expect(card?.rows.map(\.title) == ["Google Chrome", "Google Drive"], "\(String(describing: card))")
        agent.receive(.talk("Open Photoshop"))
        try await settle()
        try expect(card?.title == "No app is called “Photoshop”" && apps.opened.count == 1, "\(String(describing: card))")
        // It may still be a question.
        engine.settings.providers = [ProviderConfig(id: "made-up", name: "Made-up", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "made-up"
        engine.answer = { .answered(id: $0, answer: "Turn the handle.") }
        agent.receive(.talk("Can you open a jammed door?"))
        try await settle()
        agent.receive(.talk("Can you open Photoshop?"))
        try await settle()
        try expect(engine.questions.count == 2 && card?.line == "Turn the handle.", "\(engine.questions) \(String(describing: card))")
        apps.opens = false
        agent.receive(.talk("Open Spotify"))
        try await settle()
        try expect(card?.mark == .failed, "\(String(describing: card))")
        agent.receive(.escape)
        try await settle()
        // The real list has the apps of macOS and nothing but apps.
        let real = await InstalledApps().installed()
        try expect(real.contains { $0.file == "Calculator" } && real.contains { $0.file == "Finder" } && real.allSatisfy { $0.path.hasSuffix(".app") && !$0.name.hasSuffix(".app") }, "\(real.count)")
        print("PASS opening: one app by its name, a page with https, two that fit, none that fits, and the question behind it")
    }

    /// Five minutes on a real status item. A locked build Mac can exercise the animation too.
    /// Simulating activity still pays for every system query and never injects input.
    static func checkBuddyIdle() async throws {
        let item = NSStatusBar.system.statusItem(withLength: LayoutSize.statusItem)
        defer { NSStatusBar.system.removeStatusItem(item) }
        guard let button = item.button else { throw EngineFailure(message: "Missing status button") }
        let active = CommandLine.arguments.contains("--simulate-active")
        var simulated = 0
        let menu = Buddy.Menu {
            if HelperAgent.canGlance { return true }
            if active { simulated += 1 }
            return active
        }
        menu.show(.idle, on: button)
        defer { menu.show(nil, on: button) }
        try await Task.sleep(for: .seconds(1))
        let start = CACurrentMediaTime()
        let cpu = clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID)
        for minute in 1...5 {
            try await Task.sleep(for: .seconds(max(0, start + Double(minute * 60) - CACurrentMediaTime())))
            let seconds = Double(clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID) - cpu) / 1e9
            let elapsed = CACurrentMediaTime() - start
            precondition(button.image?.isTemplate == true)
            print(String(format: "Buddy %.4f CPU seconds in %.3f seconds, %.4f%% of a core, %d glances, %d simulated activity checks",
                         seconds, elapsed, 100 * seconds / elapsed, menu.glances, simulated))
        }
        if active { precondition((2...4).contains(menu.glances)) }
    }

    /// He moves while something happens, rests on a card that stays, and comes back to the same place after a poke or a pull.
    private static func checkBuddyLife() {
        var life = Buddy.Life()
        precondition(life.wait(.done, age: 0.2, at: 0.2) < 0.02, "The hop is not smooth")
        precondition(life.wait(.done, age: 20, at: 20) > 2, "A card that stays keeps drawing")
        let calm = life.act(.waiting, age: 20, at: 20)
        life.poke(at: 20)
        let squashed = life.act(.waiting, age: 20, at: 20)
        precondition(squashed.stretch < calm.stretch - 0.2 && squashed.splash != nil && squashed.mouth > 0.9)
        precondition(life.wait(.waiting, age: 20, at: 20.1) < 0.02)
        life.drag(by: CGVector(dx: 0.4, dy: 0.8))
        precondition(life.act(.waiting, age: 22, at: 22).stretch > 1.15)
        life.release(at: 22)
        let after = life.act(.waiting, age: 23.5, at: 23.5)
        precondition(after.stretch == 1 && after.roll == 0 && after.shift == .zero && after.splash == nil, "\(after)")
        for time in [30, 30.2, 30.4] { life.poke(at: time) }
        precondition(abs(life.act(.waiting, age: 26.7, at: 30.7).roll) > 1, "Three pokes do not turn him over")
        for pose in Buddy.allCases {
            for step in 0..<360 {
                let time = Double(step) / 30, act = Buddy.Life().act(pose, age: time, at: time, voice: 1)
                precondition(act.shift.y >= 0 && act.shift.y < 0.3 && (0.6...1.45).contains(act.stretch), "\(pose) leaves its place at \(time)")
            }
        }
        print("PASS Buddy acts out his pose, answers a poke and a pull, and rests on a card that stays")
    }

    private static func checkBuddyControls() async throws {
        let limit = UInt64(DesignTokens.DurationMs.buddyIdleLimit)
        precondition(Buddy.Menu.permitsGlance(away: false, idle: limit - 1, lowPower: false, reduced: false))
        precondition(!Buddy.Menu.permitsGlance(away: true, idle: 0, lowPower: false, reduced: false))
        precondition(!Buddy.Menu.permitsGlance(away: false, idle: limit, lowPower: false, reduced: false))
        precondition(!Buddy.Menu.permitsGlance(away: false, idle: 0, lowPower: true, reduced: false))
        precondition(!Buddy.Menu.permitsGlance(away: false, idle: 0, lowPower: false, reduced: true))
        let engine = MockEngineClient()
        engine.settings.helper.talk = true
        engine.settings.providers = [ProviderConfig(id: "test", name: "Test", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "test"
        engine.answer = { .answered(id: $0, answer: "About 384,400 km.") }
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: AgendaSample(), shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        let question = "How far is the Moon?"
        agent.receive(.talk(question))
        try await Task.sleep(for: .milliseconds(400))
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }),
              let view = window.contentView as? PillView,
              let field = view.subviews.compactMap({ $0 as? NSTextField }).first else {
            throw EngineFailure(message: "Missing follow-up field")
        }
        precondition(!window.canBecomeKey && !window.isKeyWindow)
        try press(CoreCopy.buddyKeepOpen)
        precondition(view.button(for: .pin)?.accessibilityLabel() == CoreCopy.buddyUnpin)
        try press(CoreCopy.buddyUnpin)
        precondition(field.accessibilityPerformPress() && field.currentEditor() != nil)
        precondition(view.button(for: .send)?.isAccessibilityEnabled() == false)
        field.currentEditor()?.insertText("How far is the Sun?")
        guard let send = view.button(for: .send), send.isAccessibilityEnabled(), send.accessibilityPerformPress() else {
            throw EngineFailure(message: "Cannot send a question")
        }
        try await Task.sleep(for: .milliseconds(400))
        // A follow-up takes the earlier question and answer of the card along.
        let followUp = #"{"question":"How far is the Sun?","earlier":[{"question":"How far is the Moon?","answer":"About 384,400 km."}]}"#
        precondition(engine.questions == [question, followUp] && !window.canBecomeKey, "\(engine.questions)")
        guard let next = view.subviews.compactMap({ $0 as? NSTextField }).first, next.accessibilityPerformPress(),
              let editor = next.currentEditor() as? NSTextView else {
            throw EngineFailure(message: "Missing the next follow-up field")
        }
        editor.insertText("How fast does light travel?", replacementRange: editor.selectedRange())
        editor.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        try await Task.sleep(for: .milliseconds(400))
        precondition(engine.questions.last?.hasPrefix(#"{"question":"How fast does light travel?","earlier":[{"question":"How far is the Moon?""#) == true && !window.canBecomeKey,
                     "\(engine.questions)")
        try press(CoreCopy.updateClose)
        try await Task.sleep(for: .milliseconds(300))
        precondition(pill.isGone)
        var opened = false
        pill.openUpdate = { opened = true }
        pill.offerUpdate("1.2.3")
        await view.waitForCard()
        precondition(view.state.buddy == .idle)
        try press(CoreCopy.helperOpen)
        await view.waitForCard()
        precondition(opened && pill.isGone)
        print("PASS pin, unpin, typed follow-up, close and opening a ready update")
    }

    /// An answer from the web shows its pages, and only a click opens one. No browser opens here.
    private static func checkSources() async throws {
        func settle() async throws { try await Task.sleep(for: .milliseconds(500)) }
        let engine = MockEngineClient()
        engine.settings.helper.talk = true
        engine.settings.providers = [ProviderConfig(id: "test", name: "Test", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "test"
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: AgendaSample(), shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }

        // While it searches the card says so, and the question stays.
        let question = "Does the ferry to Lisbon run in a storm?"
        engine.answerParts = ["Let me look.", ""]
        engine.answer = { id in
            try? await Task.sleep(for: .milliseconds(900))
            return .answered(id: id, answer: "Yes, from 15:00 ([weather.example](https://www.weather.example/lisbon?utm_source=openai)).",
                             sources: ["https://www.weather.example/lisbon?utm_source=openai", "http://plain.example", "file:///etc/hosts", "https://news.example.org/rain"])
        }
        agent.receive(.talk(question))
        try await settle()
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }),
              let view = window.contentView as? PillView else { throw EngineFailure(message: "Missing card") }
        precondition(engine.searches == [true] && card?.mark == .asking && card?.title == "Looking it up…", "\(String(describing: card))")
        precondition(view.accessibilityLabel() == "Looking it up…" && view.accessibilityValue() as? String == question)

        try await settle()
        await view.waitForCard()
        precondition(card?.line == "Yes, from 15:00.", "\(String(describing: card))")
        let first = "https://www.weather.example/lisbon", second = "https://news.example.org/rain"
        guard let button = view.button(for: .source(first)), let other = view.button(for: .source(second)) else { throw EngineFailure(message: "Missing sources") }
        precondition(button.accessibilityLabel() == "Open weather.example in your browser" && button.accessibilityRole() == .button)
        let bounds = view.bounds, send = view.button(for: .send)!
        precondition(bounds.contains(button.frame) && bounds.contains(other.frame) && !button.frame.intersects(other.frame) && button.frame.minY > send.frame.maxY)
        precondition(view.subviews.filter { $0.accessibilityLabel()?.hasSuffix("in your browser") == true }.count == 2)

        // A click asks for that page, and the card stays for the other one.
        var clicked: [PillView.Action] = []
        let act = pill.onAlertAction
        pill.onAlertAction = { clicked.append($0) }
        precondition(button.accessibilityPerformPress() && other.accessibilityPerformPress())
        precondition(clicked == [.source(first), .source(second)] && card != nil)
        pill.onAlertAction = act

        engine.answerParts = []
        // Beside a long name the short ones stay whole.
        let long = "https://forecast.for-the-whole-atlantic-coast.example.net/today", whole = [button.frame.width, other.frame.width]
        engine.answer = { .answered(id: $0, answer: "Yes.", sources: [first, second, long]) }
        agent.receive(.talk(question))
        try await settle()
        await view.waitForCard()
        guard let shorts = [first, second].map({ view.button(for: .source($0))?.frame.width }) as? [CGFloat], let cut = view.button(for: .source(long)) else { throw EngineFailure(message: "Missing sources") }
        precondition(shorts == whole && cut.frame.maxX <= view.bounds.maxX, "\(shorts) \(whole)")

        // What the service gets of the user's day goes out without a search, and so does what follows.
        engine.answer = { .answered(id: $0, answer: "Yes.") }
        for words in ["Am I free at 3?", "And who won the game?"] {
            agent.receive(.talk(words))
            try await settle()
        }
        precondition(engine.searches == [true, true, false, false] && view.button(for: .source(first)) == nil, "\(engine.searches)")

        // With the user's own key the row says when Parallel does not take it, and the card that nothing was looked up.
        var row: FfiConnection? { agent.state.connections.first { $0.id == "web_search" } }
        agent.request(.look)
        precondition(row?.state == .off && row?.action?.step == .connect, "\(String(describing: row))")
        engine.connectSearch(key: "made-up")
        agent.request(.searchKey(.fine))
        precondition(row?.state == .on && row?.action?.step == .manage, "\(String(describing: row))")
        for (searched, state) in [(FfiSearched.badKey, FfiConnectionState.needsYou), (.failed, .needsYou), (.found, .on), (.noCredit, .needsYou)] {
            agent.receive(.escape)
            engine.answer = { .answered(id: $0, answer: "Perhaps.", searched: searched) }
            agent.receive(.talk("Who won the game?"))
            try await settle()
            precondition(row?.state == state && (card?.line == "Perhaps.") == (searched == .found), "\(searched) \(String(describing: row))")
        }
        engine.disconnectSearch()
        agent.request(.searchKey(.fine))
        precondition(row?.state == .off)
        agent.receive(.escape)
        try await settle()
        print("PASS an answer from the web shows its pages, which open on a click, and nothing of the day is searched for")
    }

    private static func checkConversation() async throws {
        defer { ScreenLayout.pretendNotch = nil }
        let question = "How far is the moon?"
        let sample = HelperSample()
        sample.say(question)
        let thinking = sample.view().alert!
        let first = "About 384,000 kilometres away on average. Light takes a little over a second to travel from the surface of the Moon to us here on Earth. The exact distance changes throughout the month because the Moon follows an elliptical orbit around the Earth and moves closer to us and then farther away again. At its closest it is about 363,000 kilometres away, and at its farthest about 405,000. When a full Moon falls on the closest point, it looks a little larger and brighter than usual, which many people call a supermoon. A radio signal to the Moon and back takes about two and a half seconds, which is why the talks with the astronauts had those short pauses."
        // Longer than a card takes, so its last sentence goes.
        let long = first + " The astronauts of Apollo needed about three days for the journey, while a car at motorway speed would need more than five months without a single stop, and an ordinary airliner, if it could fly there at all, would still need around eighteen days to cover all of that distance, without any time to refuel or to change the crew on the way there, and nobody on board would have much to look at during those long days in between."
        sample.say(question, { .answered(id: $0, answer: long) })
        let reply = sample.view().alert!
        precondition(reply.line == first)
        for notch in [nil, CGSize(width: 200, height: 38)] as [CGSize?] {
            ScreenLayout.pretendNotch = notch
            let pill = RecordingPill(engine: MockEngineClient(), chooseModel: {})
            var announcements: [String] = []
            pill.announce = { announcements.append($0) }
            pill.receive(.talkStarted)
            pill.receive(.statusChanged(.recording(.hold)))
            pill.receive(.partialText(question))
            guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }),
                  let view = window.contentView as? PillView else { throw EngineFailure(message: "Missing conversation") }
            await view.waitForCard()
            let anchor = window.frame.maxY
            let width = view.displayed.width
            let leading = view.displayed.leading
            precondition(window.screen?.frame.maxY == anchor, "Buddy should touch the top edge")
            precondition(view.accessibilityValue() as? String == question && width == AlertLayout.width)
            pill.receive(.statusChanged(.transcribing))
            precondition(view.accessibilityLabel() == thinking.title)
            pill.receive(.statusChanged(.ready))
            pill.tell(thinking, question: question)
            precondition(view.accessibilityLabel() == "Thinking…" && view.accessibilityValue() as? String == question)
            for count in [5, 14, 42, 58, 139, 320, 480, reply.line.count, 975, 979, 983, 987, 991, 995] {
                var next = reply
                next.line = String(long.prefix(count))
                next.step = .nothing
                next.button = ""
                pill.tell(next)
                try await Task.sleep(for: .milliseconds(50))
                let frame = view.displayed
                precondition(window.isVisible && window.frame.maxY == anchor && frame.width == width && frame.leading == leading)
                precondition(frame.alpha == 1 && frame.layers.count == 1 && frame.layers[0].weight == 1)
                precondition(frame.layers[0].face.message.joined(separator: " ") == next.line.trimmingCharacters(in: .whitespaces))
            }
            precondition(announcements.isEmpty && view.button(for: .copyAnswer) == nil)
            await view.waitForCard()
            let tall = view.displayed.height
            pill.tell(reply)
            precondition(view.displayed.height == tall && window.frame.maxY == anchor)
            await view.waitForCard()
            guard view.displayed.height < tall && view.bounds.height == view.intrinsicContentSize.height else {
                throw EngineFailure(message: "Answer did not shrink from \(tall) to \(view.displayed.height). Panel \(view.bounds.height), expected \(view.intrinsicContentSize.height).")
            }
            precondition(window.frame.maxY == anchor && view.button(for: .copyAnswer) != nil)
            precondition(announcements == [PillState.alert(reply).message])
            var copied: PillView.Action?
            pill.onAlertAction = { copied = $0 }
            try press(CoreCopy.copy)
            precondition(copied == .step(.copy(text: reply.line)))
            pill.tell(nil)
            await view.waitForCard()
            precondition(pill.isGone)
        }
        print("PASS speech, growing answers and a shorter final sentence share one card, with Copy and one announcement")
    }
}
#endif
