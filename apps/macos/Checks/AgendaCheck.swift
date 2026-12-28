#if BEHAVIOR
import EventKit
import InflectCore
import SwiftUI

/// The calendar and the reminders, always with made-up ones. Nothing here reads those of this Mac.
extension Behavior {
    /// The cards: their buttons, the small menu, and the rows in the menu bar.
    static func checkAgenda() async throws {
        typealias Sample = AgendaSample
        defer { ScreenLayout.pretendNotch = nil }
        for notch in [nil, CGSize(width: 220, height: 38)] as [CGSize?] {
            ScreenLayout.pretendNotch = notch
            let sample = HelperSample(nil), pill = RecordingPill(engine: MockEngineClient(), chooseModel: {})
            var asked: [PillView.Action] = [], over: [Bool] = []
            pill.onAlertAction = { asked.append($0) }
            pill.onAlertHover = { over.append($0) }
            sample.agenda("9:50", AgendaItems(events: [Sample.event(0, "10:00", "Design review", call: true)]))
            let card = sample.view().alert
            pill.tell(card)
            try await Task.sleep(for: .milliseconds(300))
            guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }), let view = window.contentView as? PillView,
                  view.accessibilityLabel() == "Design review in 10 minutes", !window.canBecomeKey else { throw EngineFailure(message: "Missing card of an event") }
            precondition(view.subviews.allSatisfy { view.bounds.contains($0.frame) }, "a button lies outside the card")
            var offered: [String] = []
            pill.openMore = { menu, _ in
                offered = menu.items.map(\.title)
                precondition(over.last == true, "the card would leave under its menu")
                menu.performActionForItem(at: 0)
            }
            try press(CoreCopy.agendaJoin)
            try press(CoreCopy.helperLater)
            try press(CoreCopy.agendaMore)
            precondition(asked == [.step(card!.step), .later, .stopKind] && card!.button == CoreCopy.agendaJoin && offered == [CoreCopy.agendaStop] && over.last == false,
                         "the buttons asked for \(asked)")
            sample.stopKind()
            pill.tell(sample.view().alert)
            try await Task.sleep(for: .milliseconds(300))
            try press(CoreCopy.undo)
            precondition(asked.last == .step(.undo))
            pill.tell(nil)
            try await Task.sleep(for: .milliseconds(300))
        }

        let engine = MockEngineClient(), sample = HelperSample(), store = Store(engine), screen = NSScreen.screens[0]
        let visible = ScreenLayout(screen).usable, popover = StatusPopover()
        popover.present(MenuPopover(open: { _ in }, setup: {}, demo: {}).onset(store),
                        for: CGRect(x: visible.midX - 16, y: visible.maxY + 4, width: 32, height: 22), on: screen)
        defer { popover.close() }
        guard let host = popover.contentViewController?.view, let window = host.window else { throw EngineFailure(message: "Menu did not open") }
        func rows(_ part: String) async throws -> [NSObject] {
            await Task.detached {
                var windows: CFTypeRef?
                _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
            }.value
            try await Task.sleep(for: .milliseconds(400))
            return elements(host).filter { ($0.value(forKey: "accessibilityLabel") as? String)?.contains(part) == true
                && $0.value(forKey: "accessibilityRole") as? String == NSAccessibility.Role.button.rawValue }
        }
        sample.agenda("9:52", AgendaItems(events: [Sample.event(0, "10:00", "Item one", call: true), Sample.event(0, "11:00", "Item two"),
                                                  Sample.event(1, "11:00", "Item three"), Sample.event(1, "12:00", "Item four")]))
        engine.helper.view = sample.view()
        let shown = try await rows("Item ")
        guard shown.count == 3, let frame = shown[0].value(forKey: "accessibilityFrame") as? CGRect else {
            throw EngineFailure(message: "The menu shows \(shown.count) of the next three things")
        }
        click(window.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY)), in: window)
        try await Task.sleep(for: .milliseconds(100))
        guard case .openItem(let id, joins: true) = engine.helperRequests.last, id.hasSuffix(" Item one") else { throw EngineFailure(message: "The row asked \(engine.helperRequests)") }
        for thread in 0..<4 { sample.news("waiting", thread) }
        engine.helper.view = sample.view()
        let (threads, items) = (try await rows(CoreCopy.helperWaits).count, try await rows("Item ").count)
        guard (threads, items) == (2, 2) else { throw EngineFailure(message: "\(threads) threads and \(items) items share the menu") }
        print("PASS cards of the calendar and the reminders, no more of a kind, and what is coming up in the menu")
    }

    /// macOS asks only at the click, and nothing is read without its yes.
    static func checkAgendaSource() async throws {
        func settle() async throws { try await Task.sleep(for: .milliseconds(150)) }
        let engine = MockEngineClient(), sample = AgendaSample(), now = Date.now
        var event = AgendaSample.event(0, "0:00", "Made-up event")
        (event.start, event.end) = (now.addingTimeInterval(120).ms, now.addingTimeInterval(3600).ms)
        sample.items.events = [event]
        sample.items.reminders = [FfiAgendaReminder(id: "r", title: "Made-up reminder", due: now.addingTimeInterval(180).ms, wholeDay: false)]
        let agent = HelperAgent(engine: engine, pill: RecordingPill(engine: engine, chooseModel: {}), agenda: sample, shots: ScreenshotSample(), apps: AppSample())
        defer { agent.stop() }
        agent.start()
        try await settle()
        precondition(sample.asked.isEmpty && sample.reads == 0 && agent.state.calendar == nil, "something was read while all is off")

        engine.settings.helper.calendar = true
        agent.settingsChanged()
        try await settle()
        precondition(sample.asked.isEmpty && sample.reads == 0 && agent.state.calendar == .unasked, "asked without a click")
        agent.request(.allow(.calendar))
        precondition(agent.state.calendar == .asking)
        try await settle()
        precondition(sample.asked == [.calendar] && sample.reads == 1 && agent.state.calendar == .granted)
        precondition(agent.state.view.coming.map(\.title) == ["Made-up event"], "read what was not on: \(agent.state.view.coming)")
        agent.settingsChanged()
        try await settle()
        precondition(sample.reads == 1, "a setting that has no part in it read the calendar again")

        engine.settings.helper.reminders = true
        agent.settingsChanged()
        agent.request(.allow(.reminders))
        try await settle()
        precondition(agent.state.view.coming.count == 2)
        sample.items.events = []
        sample.onChange?()
        try await Task.sleep(for: .milliseconds(700))
        precondition(agent.state.view.coming.map(\.title) == ["Made-up reminder"], "a deleted event stayed")

        // The user takes it back in System Settings, and then turns both off.
        (sample.answers[.calendar], sample.answers[.reminders]) = (.limited, .refused)
        agent.request(.look)
        try await settle()
        precondition(agent.state.calendar == .limited && agent.state.reminders == .refused && agent.state.view.coming.isEmpty && sample.rested)
        (engine.settings.helper.calendar, engine.settings.helper.reminders) = (false, false)
        agent.settingsChanged()
        precondition(agent.state.calendar == nil && agent.state.reminders == nil)

        // The words of EventKit, on items that are in no calendar.
        let store = EKEventStore()
        let made = EKEvent(eventStore: store)
        (made.title, made.location, made.notes) = ("Lunch", "Harbour", "https://zoom.us/j/1")
        (made.startDate, made.endDate) = (now, now.addingTimeInterval(1800))
        made.setValue(900, forKey: "travelTime")
        let record = EventKitAgenda.record(made)
        precondition(record.title == "Lunch" && record.place == "Harbour" && record.texts == ["https://zoom.us/j/1"]
                     && record.start / 1000 == now.ms / 1000 && record.travelMs == 900_000 && !record.allDay && !record.skipped, "\(record)")
        let reminder = EKReminder(eventStore: store)
        precondition(EventKitAgenda.record(reminder) == nil)
        reminder.dueDateComponents = DateComponents(year: 2026, month: 12, day: 22)
        precondition(EventKitAgenda.record(reminder)?.wholeDay == true)
        reminder.dueDateComponents = DateComponents(timeZone: TimeZone(identifier: "Asia/Tokyo"), year: 2025, month: 12, day: 23, hour: 9, minute: 0)
        precondition(EventKitAgenda.record(reminder).map { !$0.wholeDay && $0.due == AgendaSample.time(0, "0:00") } == true,
                     "\(String(describing: EventKitAgenda.record(reminder)))")

        let berlin = TimeZone(identifier: "Europe/Berlin")!, march = Date(ms: 1_774_746_000_000)
        let zone = FfiAgendaZone(berlin, around: march.addingTimeInterval(-86_400), locale: Locale(identifier: "de_DE"))
        precondition(zone.offsets == [FfiAgendaOffset(since: 0, seconds: 3600), FfiAgendaOffset(since: march.ms, seconds: 7200)] && !zone.twelveHours)
        precondition(FfiAgendaZone(berlin, around: march.addingTimeInterval(-2_592_000), locale: Locale(identifier: "en_US")).offsets.count == 1)
        precondition(FfiAgendaZone(berlin, locale: Locale(identifier: "en_US")).twelveHours)
        print("PASS the calendar and the reminders are read only when on and allowed, follow changes, and let go")
    }
}
#endif
