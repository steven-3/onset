import AppKit
import InflectCore

/// Days beside each other, as in a calendar: the date on top, and what is on each below it. A trip of several days is one bar
/// across them.
struct WeekParts: ShownParts {
    /// Something without a time that goes on for these days.
    private struct Span {
        let event: FfiShownEvent
        let days: ClosedRange<Int>
        let lane: Int
        let frame: CGRect
    }
    private struct Block {
        let event: FfiShownEvent
        let frame: CGRect
        let lines: [String]
        var hasTime: Bool { !event.isWholeDay }
    }

    private typealias Bar = DesignTokens.Bar
    private static let gap = Space.tight
    private static let pad = Bar.showEvent
    /// More days than these need the wide card.
    static func isWide(_ agenda: FfiShownAgenda) -> Bool { agenda.layout == .columns && agenda.days.count > 4 }

    private let days: [FfiShownDay]
    private let box: CGRect
    /// Where each day begins and ends, on whole points.
    private let columns: [(x: CGFloat, width: CGFloat)]
    private let head: CGFloat
    private var spans: [Span] = []
    private var blocks: [Block] = []
    private var notes: [(words: String, day: Int, middle: CGFloat)] = []
    private(set) var bottom: CGFloat
    private(set) var spots: [ShowLayout.Spot] = []
    let spoken: String

    init(_ agenda: FfiShownAgenda, box: CGRect) {
        (days, self.box) = (agenda.days, box)
        let step = (box.width + Self.gap) / CGFloat(days.count)
        let columns = days.indices.map { day in
            let x = round(box.minX + CGFloat(day) * step)
            return (x: x, width: round(box.minX + CGFloat(day + 1) * step) - Self.gap - x)
        }
        self.columns = columns
        head = box.minY + Bar.alertRow + Bar.showToday + Space.small
        spoken = AgendaParts.spoken(agenda)
        bottom = head

        // What goes on for several days in a row. Each takes the first line that is free on all of them.
        var ends: [Int] = []
        for (day, it) in days.enumerated() {
            for event in it.events where event.isWholeDay && !event.isReminder && !(day > 0 && days[day - 1].events.contains { $0.id == event.id }) {
                var last = day
                while last + 1 < days.count, days[last + 1].events.contains(where: { $0.id == event.id }) { last += 1 }
                guard last > day else { continue }
                let lane = ends.firstIndex { $0 < day } ?? ends.count
                if lane == ends.count { ends.append(last) } else { ends[lane] = last }
                let frame = CGRect(x: columns[day].x, y: head + CGFloat(lane) * (Bar.showLine + Space.unit), width: columns[last].x + columns[last].width - columns[day].x, height: Bar.showLine)
                spans.append(Span(event: event, days: day...last, lane: lane, frame: frame))
                spots.append(ShowLayout.Spot(frame: frame, action: .step(.event(id: event.id)), name: "\(event.title), \(it.label)"))
            }
        }
        for (day, it) in days.enumerated() {
            // Below those that are above this day, so that a free place stays none.
            let above = spans.filter { $0.days.contains(day) }.map { $0.lane + 1 }.max() ?? 0
            var y = head + CGFloat(above) * (Bar.showLine + Space.unit)
            let own = it.events.filter { event in !spans.contains { $0.event.id == event.id && $0.days.contains(day) } }
            let (x, width) = columns[day]
            for event in own.filter(\.isWholeDay) + own.filter({ !$0.isWholeDay }) {
                let lines = ShowType.lines(event.title, width: width - 2 * Self.pad, font: ShowType.small, most: own.count > 2 ? 3 : 5)
                let height = CGFloat(lines.count + (event.isWholeDay ? 0 : 1)) * Self.line + 2 * Space.unit
                let frame = CGRect(x: x, y: y, width: width, height: height)
                blocks.append(Block(event: event, frame: frame, lines: lines))
                spots.append(ShowLayout.Spot(frame: frame, action: .step(event.isThread ? .open(id: event.id) : .event(id: event.id)),
                                             name: [event.title, it.label, event.when].filter { !$0.isEmpty }.joined(separator: ", ")))
                y += height + Space.unit
            }
            if !it.note.isEmpty {
                notes.append((it.note, day, y + Bar.showLine / 2))
                y += Bar.showLine
            }
            bottom = max(bottom, y)
        }
    }

    private static let line = Space.card + Space.optical

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        for (index, day) in days.enumerated() {
            let (x, width) = columns[index], free = day.events.isEmpty
            canvas.text(day.name, x: x, width: width, middle: box.minY + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted, align: .center)
            let mark = Bar.showToday, number = CGRect(x: x + (width - mark) / 2, y: box.minY + Bar.alertRow, width: mark, height: mark)
            if day.isToday { canvas.fill(number, Ink.blood, radius: mark / 2) }
            canvas.text(day.number, x: number.minX, width: mark, middle: number.midY, font: ShowType.strong, color: free && !day.isToday ? Ink.barMuted : Ink.barText, align: .center)
        }
        for span in spans {
            canvas.fill(span.frame, Ink.bloodDeep, radius: Radius.badge)
            canvas.text(span.event.title, x: span.frame.minX + Self.pad, width: span.frame.width - 2 * Self.pad, middle: span.frame.midY, font: ShowType.small)
        }
        for block in blocks {
            canvas.fill(block.frame, block.hasTime || block.event.isReminder ? Ink.barControl : Ink.bloodDeep, radius: Radius.badge)
            let x = block.frame.minX + Self.pad, room = block.frame.width - 2 * Self.pad
            var middle = block.frame.minY + Space.unit + Self.line / 2
            if block.hasTime {
                canvas.text(block.event.when, x: x, width: room, middle: middle, font: ShowType.small, color: block.event.isThread ? Ink.buddyWaitingWord : Ink.buddySchedule)
                middle += Self.line
            }
            for line in block.lines {
                canvas.text(line, x: x, width: room, middle: middle, font: ShowType.small)
                middle += Self.line
            }
        }
        for note in notes {
            canvas.text(note.words, x: columns[note.day].x, width: columns[note.day].width, middle: note.middle, font: ShowType.small, color: Ink.barMuted, align: .center)
        }
    }
}
