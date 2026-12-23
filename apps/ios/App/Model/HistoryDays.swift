import Foundation

/// The dictations of one day, under its heading.
struct HistoryDay: Identifiable, Equatable {
    let id: Date
    let title: String
    let dictations: [Dictation]

    /// Newest day first. A search looks at the clean text and at the words as spoken.
    static func group(
        _ dictations: [Dictation], matching query: String = "",
        now: Date = Date(), calendar: Calendar = .current
    ) -> [HistoryDay] {
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let found = query.isEmpty ? dictations : dictations.filter {
            $0.text.localizedStandardContains(query) || $0.heard.localizedStandardContains(query)
        }
        return Dictionary(grouping: found) { calendar.startOfDay(for: $0.date) }
            .sorted { $0.key > $1.key }
            .map { HistoryDay(id: $0.key, title: title($0.key, now: now, calendar: calendar), dictations: $0.value) }
    }

    private static func title(_ day: Date, now: Date, calendar: Calendar) -> String {
        if calendar.isDate(day, inSameDayAs: now) { return said.today }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now),
           calendar.isDate(day, inSameDayAs: yesterday) { return said.yesterday }
        let isThisYear = calendar.isDate(day, equalTo: now, toGranularity: .year)
        let style = Date.FormatStyle(calendar: calendar, timeZone: calendar.timeZone).weekday(.wide).day().month(.wide)
        return day.formatted(isThisYear ? style : style.year())
    }
}

extension Dictation {
    var time: String { date.formatted(date: .omitted, time: .shortened) }

    /// Where the words were for, and the mode. iOS does not tell a keyboard which app it is in, so
    /// only Onset itself has a name here.
    var place: String { (origin == .app ? "Onset · " : "") + AppModes.name(mode) }

    static func clock(_ seconds: Double) -> String {
        let seconds = Int(max(0, seconds).rounded(.down))
        return "\(seconds / 60):" + (seconds % 60 < 10 ? "0" : "") + "\(seconds % 60)"
    }
}
