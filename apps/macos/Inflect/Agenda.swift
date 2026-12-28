import AppKit
import EventKit
import InflectCore

nonisolated enum AgendaKind: String, Codable, Sendable { case calendar, reminders }

/// Whether macOS lets Onset read the calendars or the reminders.
nonisolated enum AgendaAccess: String, Codable, Sendable {
    /// `limited` may add events and not read them.
    case unasked, asking, granted, limited, refused
}

nonisolated struct AgendaItems: Sendable {
    var events: [FfiAgendaEvent] = []
    var reminders: [FfiAgendaReminder] = []
}

/// Where events and reminders come from. Checks and the demo have made-up ones, and never touch those
/// of the user.
protocol AgendaSource: AnyObject {
    /// Something in it changed.
    var onChange: (() -> Void)? { get set }
    func access(_ kind: AgendaKind) -> AgendaAccess
    /// macOS asks the user, the first time.
    func ask(_ kind: AgendaKind) async
    func read(_ kinds: Set<AgendaKind>, _ span: FfiAgendaSpan) async -> AgendaItems
    /// Marks a reminder as done.
    func done(_ id: String) async -> Bool
    /// Puts a reminder on the list that Reminders uses for new ones. Answers with its id.
    func add(_ title: String, due: UInt64, wholeDay: Bool, repeats: FfiRepeat?) async -> String?
    /// All reminders that are not done, also those without a day.
    func open() async -> [FfiOpenReminder]
    /// Marks a reminder as done, gives it another time, or leaves it as it was before its last change.
    func change(_ id: String, to: FfiReminderTo) async -> Bool
    /// Takes out a reminder that `add` made.
    func remove(_ id: String) async -> Bool
    /// Puts an event into the calendar that Calendar uses for new ones. Answers with its id.
    func addEvent(_ title: String, start: UInt64, end: UInt64, wholeDay: Bool) async -> String?
    /// Takes out an event that `addEvent` made.
    func removeEvent(_ id: String) async -> Bool
    /// Where the event or the reminder opens in its own app.
    func page(_ link: FfiAgendaLink) -> URL?
    /// Nothing is read any more.
    func rest()
}

/// The calendars and reminders of this Mac. It reads on a thread of its own, and there is no store
/// until something is read.
final class EventKitAgenda: AgendaSource {
    /// EventKit allows its store to be used from any thread.
    private nonisolated struct Store: @unchecked Sendable { let store = EKEventStore() }
    private var held: Store?
    private var observer: NSObjectProtocol?
    var onChange: (() -> Void)?

    private var store: Store {
        if let held { return held }
        let new = Store()
        held = new
        observer = NotificationCenter.default.addObserver(forName: .EKEventStoreChanged, object: new.store, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.onChange?() }
        }
        return new
    }

    func rest() {
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = nil
        held = nil
    }

    func access(_ kind: AgendaKind) -> AgendaAccess {
        switch EKEventStore.authorizationStatus(for: kind == .calendar ? .event : .reminder) {
        case .notDetermined: .unasked
        case .fullAccess: .granted
        case .writeOnly: .limited
        default: .refused
        }
    }

    func ask(_ kind: AgendaKind) async {
        let store = store
        // The answer is read with `access`.
        switch kind {
        case .calendar: _ = try? await store.store.requestFullAccessToEvents()
        case .reminders: _ = try? await store.store.requestFullAccessToReminders()
        }
    }

    func read(_ kinds: Set<AgendaKind>, _ span: FfiAgendaSpan) async -> AgendaItems {
        await Self.read(kinds, from: Date(ms: span.from), to: Date(ms: span.to), in: store)
    }

    @concurrent private nonisolated static func read(_ kinds: Set<AgendaKind>, from: Date, to: Date, in held: Store) async -> AgendaItems {
        let store = held.store
        var items = AgendaItems()
        if kinds.contains(.calendar) {
            let wanted = store.predicateForEvents(withStart: from, end: to, calendars: nil)
            items.events = store.events(matching: wanted).map(record)
        }
        if kinds.contains(.reminders) {
            let wanted = store.predicateForIncompleteReminders(withDueDateStarting: from, ending: to, calendars: nil)
            items.reminders = await withCheckedContinuation { done in
                store.fetchReminders(matching: wanted) { done.resume(returning: ($0 ?? []).compactMap(record)) }
            }
        }
        return items
    }

    nonisolated static func record(_ event: EKEvent) -> FfiAgendaEvent {
        // macOS has no public name for these two. Without them an event has no travel time, and a call
        // is found in the notes.
        func hidden(_ name: String) -> Any? {
            event.responds(to: Selector((name))) ? event.value(forKey: name) : nil
        }
        let travel = (hidden("travelTime") as? NSNumber)?.doubleValue ?? 0
        let me = event.attendees?.first(where: \.isCurrentUser)
        let texts = [event.url?.absoluteString, (hidden("conferenceURL") as? URL)?.absoluteString, event.location, event.notes]
        return FfiAgendaEvent(
            id: event.eventIdentifier ?? event.calendarItemIdentifier, title: event.title ?? "", place: event.location ?? "",
            texts: texts.compactMap { $0 }.filter { $0.contains("https://") },
            start: event.startDate.ms, end: event.endDate.ms, travelMs: UInt64(min(max(0, travel), 86_400) * 1000),
            allDay: event.isAllDay,
            skipped: event.status == .canceled || me?.participantStatus == .declined || event.calendar?.type == .birthday)
    }

    nonisolated static func record(_ reminder: EKReminder) -> FfiAgendaReminder? {
        guard let parts = reminder.dueDateComponents else { return nil }
        // Without a zone of its own it is due at that time wherever the Mac is.
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = parts.timeZone ?? .current
        guard let due = calendar.date(from: parts) else { return nil }
        return FfiAgendaReminder(id: reminder.calendarItemIdentifier, title: reminder.title ?? "", due: due.ms, wholeDay: parts.hour == nil)
    }

    func done(_ id: String) async -> Bool { await Self.done(id, in: store) }

    @concurrent private nonisolated static func done(_ id: String, in held: Store) async -> Bool {
        guard let reminder = held.store.calendarItem(withIdentifier: id) as? EKReminder else { return false }
        reminder.isCompleted = true
        do { try held.store.save(reminder, commit: true) } catch { return false }
        return true
    }

    func open() async -> [FfiOpenReminder] { await Self.open(in: store) }

    @concurrent private nonisolated static func open(in held: Store) async -> [FfiOpenReminder] {
        let store = held.store, wanted = store.predicateForIncompleteReminders(withDueDateStarting: nil, ending: nil, calendars: nil)
        return await withCheckedContinuation { done in store.fetchReminders(matching: wanted) { done.resume(returning: ($0 ?? []).map(openRecord)) } }
    }

    nonisolated static func openRecord(_ reminder: EKReminder) -> FfiOpenReminder {
        let dated = record(reminder)
        return FfiOpenReminder(id: reminder.calendarItemIdentifier, title: reminder.title ?? "", due: dated?.due, wholeDay: dated?.wholeDay ?? true, repeats: reminder.hasRecurrenceRules)
    }

    /// What a change puts another value in the place of.
    nonisolated struct Before: Sendable {
        let start: DateComponents?, due: DateComponents?
        /// The times of its alarms. One that goes by the due time or by a place stays as it is.
        let alarms: [Date]
        init(_ reminder: EKReminder) {
            (start, due) = (reminder.startDateComponents, reminder.dueDateComponents)
            alarms = (reminder.alarms ?? []).compactMap(\.absoluteDate)
        }
    }
    /// For Undo, until Onset ends.
    private var before: [String: Before] = [:]

    func change(_ id: String, to: FfiReminderTo) async -> Bool {
        let was = before[id]
        if case .before = to, was == nil { return false }
        guard let now = await Self.change(id, to: to, was, in: store) else { return false }
        if case .before = to { before[id] = nil } else { before[id] = now }
        return true
    }

    @concurrent private nonisolated static func change(_ id: String, to: FfiReminderTo, _ was: Before?, in held: Store) async -> Before? {
        guard let reminder = held.store.calendarItem(withIdentifier: id) as? EKReminder else { return nil }
        let now = Before(reminder)
        apply(to, was, on: reminder)
        do { try held.store.save(reminder, commit: true) } catch { return nil }
        return now
    }

    nonisolated static func apply(_ to: FfiReminderTo, _ was: Before?, on reminder: EKReminder) {
        func set(alarms: [Date]) {
            for old in reminder.alarms ?? [] where old.absoluteDate != nil { reminder.removeAlarm(old) }
            for time in alarms { reminder.addAlarm(EKAlarm(absoluteDate: time)) }
        }
        switch to {
        case .done: reminder.isCompleted = true
        case .due(let at, let wholeDay):
            let parts = parts(of: Date(ms: at), wholeDay: wholeDay)
            // It may not begin after it is due.
            if reminder.startDateComponents != nil { reminder.startDateComponents = parts }
            reminder.dueDateComponents = parts
            set(alarms: wholeDay ? [] : [Date(ms: at)])
        case .before:
            guard let was else { return }
            reminder.isCompleted = false
            (reminder.startDateComponents, reminder.dueDateComponents) = (was.start, was.due)
            set(alarms: was.alarms)
        }
    }

    func add(_ title: String, due: UInt64, wholeDay: Bool, repeats: FfiRepeat?) async -> String? {
        await Self.add(title, due: Date(ms: due), wholeDay: wholeDay, repeats: repeats, in: store)
    }

    @concurrent private nonisolated static func add(_ title: String, due: Date, wholeDay: Bool, repeats: FfiRepeat?, in held: Store) async -> String? {
        guard let list = held.store.defaultCalendarForNewReminders() else { return nil }
        let reminder = made(title, due: due, wholeDay: wholeDay, repeats: repeats, in: held.store)
        reminder.calendar = list
        do { try held.store.save(reminder, commit: true) } catch { return nil }
        return reminder.calendarItemIdentifier
    }

    /// Without a zone, so that it is due at this time wherever the Mac is.
    private nonisolated static func parts(of due: Date, wholeDay: Bool) -> DateComponents {
        Calendar(identifier: .gregorian).dateComponents(wholeDay ? [.year, .month, .day] : [.year, .month, .day, .hour, .minute], from: due)
    }

    nonisolated static func rule(_ repeats: FfiRepeat) -> EKRecurrenceRule {
        let every: EKRecurrenceFrequency = switch repeats.every {
        case .day: .daily
        case .week: .weekly
        case .month: .monthly
        case .year: .yearly
        }
        let days = (repeats.days ?? []).compactMap { EKWeekday(rawValue: Int($0) + 1) }.map { EKRecurrenceDayOfWeek($0) }
        return EKRecurrenceRule(recurrenceWith: every, interval: max(1, Int(repeats.each)), daysOfTheWeek: days.isEmpty ? nil : days,
                                daysOfTheMonth: nil, monthsOfTheYear: nil, weeksOfTheYear: nil, daysOfTheYear: nil, setPositions: nil, end: nil)
    }

    nonisolated static func made(_ title: String, due: Date, wholeDay: Bool, repeats: FfiRepeat? = nil, in store: EKEventStore) -> EKReminder {
        let reminder = EKReminder(eventStore: store)
        reminder.title = title
        reminder.dueDateComponents = parts(of: due, wholeDay: wholeDay)
        if let repeats { reminder.addRecurrenceRule(rule(repeats)) }
        // Without an alarm Reminders shows the time and stays silent.
        if !wholeDay { reminder.addAlarm(EKAlarm(absoluteDate: due)) }
        return reminder
    }

    func remove(_ id: String) async -> Bool { await Self.remove(id, in: store) }

    @concurrent private nonisolated static func remove(_ id: String, in held: Store) async -> Bool {
        guard let reminder = held.store.calendarItem(withIdentifier: id) as? EKReminder else { return false }
        do { try held.store.remove(reminder, commit: true) } catch { return false }
        return true
    }

    func addEvent(_ title: String, start: UInt64, end: UInt64, wholeDay: Bool) async -> String? {
        await Self.addEvent(title, start: Date(ms: start), end: Date(ms: end), wholeDay: wholeDay, in: store)
    }

    @concurrent private nonisolated static func addEvent(_ title: String, start: Date, end: Date, wholeDay: Bool, in held: Store) async -> String? {
        guard let calendar = held.store.defaultCalendarForNewEvents else { return nil }
        let event = madeEvent(title, start: start, end: end, wholeDay: wholeDay, in: held.store)
        event.calendar = calendar
        do { try held.store.save(event, span: .thisEvent, commit: true) } catch { return nil }
        return event.eventIdentifier
    }

    nonisolated static func madeEvent(_ title: String, start: Date, end: Date, wholeDay: Bool, in store: EKEventStore) -> EKEvent {
        let event = EKEvent(eventStore: store)
        event.title = title
        event.isAllDay = wholeDay
        event.startDate = start
        // Its last day, where the engine says when it is over.
        event.endDate = wholeDay ? max(start, end.addingTimeInterval(-1)) : end
        return event
    }

    func removeEvent(_ id: String) async -> Bool { await Self.removeEvent(id, in: store) }

    @concurrent private nonisolated static func removeEvent(_ id: String, in held: Store) async -> Bool {
        guard let event = held.store.event(withIdentifier: id) else { return false }
        do { try held.store.remove(event, span: .thisEvent, commit: true) } catch { return false }
        return true
    }

    /// Apple documents neither address. One that no longer works still opens the app.
    func page(_ link: FfiAgendaLink) -> URL? {
        switch link {
        case .call(let web): return URL(string: web)
        case .event(let id, let start):
            var occurrence = ""
            if held?.store.event(withIdentifier: id)?.hasRecurrenceRules == true {
                let style = Date.ISO8601FormatStyle(dateSeparator: .omitted, timeSeparator: .omitted, timeZone: .gmt)
                occurrence = Date(ms: start).formatted(style) + "/"
            }
            let name = id.addingPercentEncoding(withAllowedCharacters: .urlHostAllowed) ?? ""
            return URL(string: "ical://ekevent/\(occurrence)\(name)?method=show&options=more")
        case .reminder(let id): return URL(string: "x-apple-reminderkit://REMCDReminder/\(id)")
        }
    }
}

extension Date {
    nonisolated init(ms: UInt64) { self.init(timeIntervalSince1970: Double(ms) / 1000) }
    nonisolated var ms: UInt64 { UInt64(max(0, timeIntervalSince1970 * 1000)) }
}

extension FfiAgendaZone {
    /// The zone of this Mac for the days that are read, or for more of them, with every change of the clock.
    init(_ zone: TimeZone = .current, around now: Date = .now, past: Double = 3, days: Double = 17, locale: Locale = .current) {
        let day: TimeInterval = 86_400
        var since = now.addingTimeInterval(-past * day)
        var offsets = [FfiAgendaOffset(since: 0, seconds: Int32(zone.secondsFromGMT(for: since)))]
        while let next = zone.nextDaylightSavingTimeTransition(after: since), next < now.addingTimeInterval(days * day) {
            offsets.append(FfiAgendaOffset(since: next.ms, seconds: Int32(zone.secondsFromGMT(for: next))))
            since = next
        }
        let hours = DateFormatter.dateFormat(fromTemplate: "j", options: 0, locale: locale) ?? ""
        self.init(offsets: offsets, twelveHours: hours.contains("a"))
    }
}
