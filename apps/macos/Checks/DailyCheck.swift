#if BEHAVIOR
import EventKit
import InflectCore
import SwiftUI

/// What Buddy does for the day. Every app, reminder and service is made up here.
extension Behavior {
    private static func settle(_ ms: Int = 500) async throws { try await Task.sleep(for: .milliseconds(ms)) }

    static func checkDaily() async throws {
        try await checkRewriting()
        try await checkReminders()
        try await checkBrief()
        try await checkToolOffer()
        try await checkGuests()
    }

    /// Like `press`, also on a card that has the keyboard.
    private static func pressOnCard(_ name: String) throws {
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }),
              let button = window.contentView?.subviews.first(where: { $0.accessibilityRole() == .button && $0.accessibilityLabel() == name }) else {
            throw EngineFailure(message: "Missing \(name)")
        }
        click(button.convert(CGPoint(x: button.bounds.midX, y: button.bounds.midY), to: nil), in: window)
    }

    /// The words, and what is refused, are tested in the engine. This is the way from the selection over the card and back.
    static func checkRewriting() async throws {
        let engine = MockEngineClient()
        engine.settings.helper.talk = true
        engine.settings.providers = [ProviderConfig(id: "made-up", name: "Made-up", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "made-up"
        engine.answer = { .answered(id: $0, answer: "I can’t come today.\nCould we meet on Thursday?") }
        let written = "I can’t come today.\nCould we meet on Thursday?"
        func select(_ text: String, at place: String = "7") { engine.selected = .text(FfiSelection(place: place, text: text, isEditable: true)) }
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: AgendaSample(), shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        agent.start()
        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }

        // Nothing is read before the user allows it, and the same click goes on with the wish.
        select("i cant come today, thursday?")
        agent.receive(.talk("Fix the grammar"))
        try await settle()
        try expect(engine.questions.isEmpty && card?.title == "Can I read what you select?" && card?.step == .seeWindow(words: "Fix the grammar"), "\(String(describing: card))")
        try press(card!.button)
        try await settle()
        try expect(engine.questions.count == 1 && engine.questions[0].contains("i cant come today") && engine.searches == [false], "\(engine.questions)")
        try expect(card?.step == .replace(text: written) && card?.line == written, "\(String(describing: card))")

        // Nothing changes in the app before the click on Replace. Copy takes the text too.
        try expect(engine.replaced.isEmpty)
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }), let view = window.contentView as? PillView,
              let field = view.subviews.compactMap({ $0 as? NSTextField }).first else { throw EngineFailure(message: "Missing the field below the new text") }
        // The keyboard goes back to the app behind the card first.
        try expect(field.accessibilityPerformPress() && window.isKeyWindow && engine.ownFields.last == .some(""))
        try pressOnCard("Replace")
        try await settle()
        try expect(engine.replaced == [written] && engine.ownFields.last == .some(nil) && !window.isKeyWindow, "\(engine.replaced) \(engine.ownFields)")
        try expect(card?.title == "Text replaced", "\(String(describing: card))")
        agent.receive(.escape)
        try await settle()

        // Another selection by then: it stays as it is, and the text is there to copy.
        select("i cant come today, thursday?")
        agent.receive(.talk("Fix the grammar"))
        try await settle()
        select("somebody else's words", at: "8")
        try press("Replace")
        try await settle()
        try expect(engine.replaced.count == 1 && card?.title == "Something else is selected now" && card?.step == .copy(text: written), "\(String(describing: card))")
        try press(CoreCopy.copy)
        try await settle(200)
        try expect(deliveryBoard.string(forType: .string) == written)
        try await settle(2500)

        // Without a selection nothing goes out.
        engine.selected = .nothing
        let asked = engine.questions.count
        agent.receive(.talk("Make this shorter"))
        try await settle()
        try expect(engine.questions.count == asked && card?.title == "Select the text first", "\(String(describing: card))")

        // In a chat the button stands above the field, and what is said next is about the new text.
        select("i cant come today, thursday?")
        agent.receive(.chatStarted)
        agent.receive(.talk("Make this shorter"))
        try await settle()
        agent.receive(.talk("And in German"))
        try await settle(5000)
        try expect(engine.questions.last?.contains("And in German") == true && engine.questions.last?.contains("earlier_wishes") == true, "\(engine.questions.last ?? "")")
        if let button = view.button(for: .step(.replace(text: written))), let below = view.subviews.compactMap({ $0 as? NSTextField }).first {
            try expect(button.frame.minY > below.frame.maxY, "\(button.frame) \(below.frame)")
        } else { throw EngineFailure(message: "Missing Replace in a chat: \(String(describing: card))") }
        agent.receive(.chatEnded(answersTheRest: false))
        agent.receive(.escape)
        try await settle()
        print("PASS rewriting: asks before it reads, Replace alone changes the text, another selection is left alone, follow-ups")
    }

    /// Which words mean which reminder is tested in the engine.
    static func checkReminders() async throws {
        let engine = MockEngineClient(), agenda = AgendaSample()
        engine.settings.helper.talk = true
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: agenda, shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        agent.start()
        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }
        var titles: [String] { agenda.items.reminders.map(\.title) }
        func say(_ words: String) async throws {
            agent.receive(.talk(words))
            try await settle()
        }
        agenda.items.reminders = [AgendaSample.reminder(nil, "Do the laundry"), AgendaSample.reminder("15:00", "Dentist about the crown"),
                                  AgendaSample.reminder("16:00", "Dentist about the bill")]

        // macOS is asked because of clear words, and never because of a statement.
        try await say("I called the bank")
        try expect(agenda.asked.isEmpty, "\(agenda.asked)")
        agent.receive(.escape)
        try await say("Check off the laundry")
        try expect(agenda.asked == [.reminders] && !titles.contains("Do the laundry") && card?.title == "Do the laundry" && card?.step == .takeBack(id: "Do the laundry"),
                   "\(String(describing: card))")
        try press(CoreCopy.undo)
        try await settle()
        try expect(titles.first == "Do the laundry" && card?.title == "Back as it was", "\(titles) \(String(describing: card))")

        // With two that fit it asks, and a click is the answer.
        try await say("Move the dentist reminder to Friday at 3")
        try expect(card?.title == "Which one?" && titles.count == 3, "\(String(describing: card))")
        guard let view = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView })?.contentView as? PillView,
              let row = view.button(for: .pickReminder("Dentist about the bill")) else { throw EngineFailure(message: "No row to pick") }
        let was = agenda.items.reminders
        try expect(row.accessibilityPerformPress())
        try await settle()
        let bill = agenda.items.reminders.first { $0.id == "Dentist about the bill" }!
        let at = Calendar.current.dateComponents([.weekday, .hour, .minute], from: Date(ms: bill.due))
        try expect(at.weekday == 6 && at.hour == 15 && at.minute == 0 && card?.title == "Dentist about the bill", "\(at) \(String(describing: card))")
        try press(CoreCopy.undo)
        try await settle()
        try expect(agenda.items.reminders.map(\.due) == was.map(\.due), "\(agenda.items.reminders)")

        // One that repeats.
        try await say("Remind me every Monday at 9 to take out the trash")
        guard let made = agenda.items.reminders.last else { throw EngineFailure(message: "No reminder") }
        try expect(agenda.rhythms[made.id] == FfiRepeat(every: .week, days: [1]) && Calendar.current.component(.weekday, from: Date(ms: made.due)) == 2, "\(agenda.rhythms)")
        try press(CoreCopy.undo)
        try await settle()
        try expect(titles.count == 3 && card?.title == "Reminder removed", "\(String(describing: card))")

        // As EventKit gets them, on no list and never saved.
        let store = EKEventStore(), noon = Date(ms: AgendaSample.time(0, "12:00")), later = noon.addingTimeInterval(86_400)
        let one = EventKitAgenda.made("Trash", due: noon, wholeDay: false, repeats: FfiRepeat(every: .week, each: 2, days: [1, 4]), in: store)
        let rule = one.recurrenceRules?.first
        try expect(rule?.frequency == .weekly && rule?.interval == 2 && rule?.daysOfTheWeek?.map(\.dayOfTheWeek) == [.monday, .thursday] && rule?.recurrenceEnd == nil, "\(String(describing: rule))")
        try expect(EventKitAgenda.openRecord(one) == FfiOpenReminder(id: one.calendarItemIdentifier, title: "Trash", due: noon.ms, wholeDay: false, repeats: true))
        let bare = EKReminder(eventStore: store)
        bare.title = "Some day"
        try expect(EventKitAgenda.openRecord(bare).due == nil)
        let whole = EventKitAgenda.made("Rent", due: noon, wholeDay: true, in: store)
        func day(_ parts: DateComponents?) -> [Int?] { [parts?.year, parts?.month, parts?.day, parts?.hour, parts?.minute] }
        for reminder in [one, bare, whole] {
            let before = EventKitAgenda.Before(reminder), record = EventKitAgenda.openRecord(reminder)
            EventKitAgenda.apply(.due(at: later.ms, wholeDay: false), nil, on: reminder)
            try expect(EventKitAgenda.openRecord(reminder).due == later.ms && reminder.alarms?.compactMap(\.absoluteDate) == [later], "\(reminder)")
            EventKitAgenda.apply(.before, before, on: reminder)
            try expect(EventKitAgenda.openRecord(reminder) == record && day(reminder.startDateComponents) == day(before.start) && (reminder.alarms ?? []).compactMap(\.absoluteDate) == before.alarms, "\(reminder)")
            EventKitAgenda.apply(.done, nil, on: reminder)
            try expect(reminder.isCompleted)
            EventKitAgenda.apply(.before, before, on: reminder)
            try expect(!reminder.isCompleted)
        }
        agent.receive(.escape)
        try await settle()
        print("PASS reminders: check off, move, which one, repeating ones, Undo for each")
    }

    /// The words, the times and the rows are tested in the engine, which gets every hour of the day there.
    static func checkBrief() async throws {
        let engine = MockEngineClient(), agenda = AgendaSample()
        engine.settings.helper.talk = true
        (engine.settings.helper.calendar, engine.settings.helper.reminders, engine.settings.helper.weatherPlace) = (true, true, "Lisbon")
        agenda.answers = [.calendar: .granted, .reminders: .granted]
        let now = Date.now
        // In any hour these are today.
        var dentist = AgendaSample.event(0, "0:00", "Made-up dentist", place: "Harbour Street 4")
        (dentist.start, dentist.end) = (now.addingTimeInterval(-600).ms, now.addingTimeInterval(600).ms)
        agenda.items = AgendaItems(events: [dentist], reminders: [FfiAgendaReminder(id: "rent", title: "Pay the made-up rent", due: Calendar.current.startOfDay(for: now).ms, wholeDay: true)])
        let forecast = FfiForecast.sample(now: HelperAgent.now)
        engine.found = { _ in
            try? await Task.sleep(for: .milliseconds(900))
            return .weather(forecast)
        }
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let agent = HelperAgent(engine: engine, pill: pill, agenda: agenda, shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        agent.start()
        try await settle()
        agent.receive(.escape)
        var view: PillView? { NSApp.windows.first { $0.isVisible && $0.contentView is PillView }?.contentView as? PillView }
        var brief: FfiShownBrief? { if case .brief(let it)? = agent.desk.threads(now: HelperAgent.now).show { it } else { nil } }

        // It is there at once, and the weather comes into it.
        agent.receive(.talk("What does my day look like?"))
        try await settle()
        guard let first = brief, let before = view?.bounds.height else { throw EngineFailure(message: "No brief: \(pill.state)") }
        let titles = first.agenda.days.flatMap(\.events).map(\.title)
        try expect(first.weather == nil && titles.contains("Pay the made-up rent"), "\(first)")
        try await settle(1500)
        guard let whole = brief, let weather = whole.weather, let view else { throw EngineFailure(message: "No weather in the brief") }
        try expect(engine.looks == [.weather(place: "Lisbon")] && engine.questions.isEmpty && weather.place == "Lisbon, Portugal", "\(whole)")
        try expect(view.bounds.height >= before && whole.agenda == first.agenda)
        guard let row = view.button(for: .step(.event(id: "rent"))), let credit = view.button(for: .source(weather.creditUrl)) else { throw EngineFailure(message: "Nothing to click in the brief") }
        try expect(credit.frame.minY > row.frame.maxY, "\(credit.frame) \(row.frame)")
        agent.receive(.escape)
        try await settle()

        // The one that comes by itself can be turned off where it stands. The hour of this check is not always a morning.
        engine.settings.helper.brief = true
        agent.settingsChanged()
        try await settle()
        agent.receive(.escape)
        _ = agent.desk.brief(zone: FfiAgendaZone(days: 400), now: HelperAgent.now)
        agent.settingsChanged()
        try await settle()
        guard brief != nil, let own = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView })?.contentView as? PillView,
              let more = own.button(for: .more), let close = own.button(for: .dismiss) else { throw EngineFailure(message: "No menu on the brief: \(pill.state)") }
        try expect(more.frame.maxX < close.frame.minX && more.frame.midY == close.frame.midY, "\(more.frame) \(close.frame)")
        pill.onAlertAction?(.stopKind)
        try await settle()
        // The card with Undo needs a free screen, which a locked Mac has not. The engine tests it.
        try expect(!engine.settings.helper.brief && brief == nil)
        print("PASS brief: the day at once, the weather when it is there, no service, rows and the credit to click, off from its own menu")
    }
}
#endif
