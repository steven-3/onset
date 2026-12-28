import AppKit
import InflectCore

/// Days, one below the other: the day at the left, and what is on it. A free day is one quiet line.
struct AgendaParts: ShownParts {
    private struct Line {
        let event: FfiShownEvent?
        let words: String
        let middle: CGFloat
    }
    private struct Block {
        let day: FfiShownDay
        let top: CGFloat
        let lines: [Line]
    }

    private typealias Bar = DesignTokens.Bar
    private let box: CGRect
    private let column: CGFloat
    private let whens: CGFloat
    private var blocks: [Block] = []
    let bottom: CGFloat
    private(set) var spots: [ShowLayout.Spot] = []
    let spoken: String

    init(_ agenda: FfiShownAgenda, box: CGRect) {
        self.box = box
        let named = agenda.days.contains { !$0.name.isEmpty }
        column = named ? Bar.showDay : 0
        whens = agenda.days.flatMap(\.events).map { ceil(PillView.measure($0.when, ShowType.line)) }.max() ?? 0
        var y = box.minY
        for (index, day) in agenda.days.enumerated() {
            if index > 0 { y += Space.small }
            let top = y
            var lines: [Line] = []
            func add(_ event: FfiShownEvent?, _ words: String) {
                lines.append(Line(event: event, words: words, middle: y + Bar.showLine / 2))
                y += Bar.showLine
            }
            for event in day.events {
                spots.append(ShowLayout.Spot(
                    frame: CGRect(x: box.minX + column - Space.small, y: y, width: box.width - column + Space.small + Space.tight, height: Bar.showLine),
                    action: agenda.picks ? .pickReminder(event.id) : .step(event.isThread ? .open(id: event.id) : .event(id: event.id)),
                    name: [event.title, day.label, event.when].filter { !$0.isEmpty }.joined(separator: ", ")))
                add(event, event.title)
            }
            if !day.note.isEmpty { add(nil, day.note) }
            if lines.isEmpty { y += Bar.showLine }
            blocks.append(Block(day: day, top: top, lines: lines))
        }
        bottom = y
        spoken = agenda.days.map { day in
            ([day.label] + day.events.map { "\($0.when) \($0.title)" } + [day.note]).filter { !$0.isEmpty }.joined(separator: ", ")
        }.joined(separator: ". ")
    }

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        for block in blocks {
            let middle = block.top + Bar.showLine / 2
            if !block.day.name.isEmpty {
                let mark = Bar.showToday, free = block.day.events.isEmpty
                canvas.text(block.day.name, x: box.minX, width: column, middle: middle, color: Ink.barMuted)
                let number = CGRect(x: box.minX + column - Space.card - mark, y: middle - mark / 2, width: mark, height: mark)
                if block.day.isToday { canvas.fill(number, Ink.blood, radius: mark / 2) }
                canvas.text(block.day.number, x: number.minX, width: number.width, middle: middle, font: ShowType.strong,
                            color: free && !block.day.isToday ? Ink.barMuted : Ink.barText, align: .center)
            }
            let left = box.minX + column
            for line in block.lines {
                guard let event = line.event else {
                    canvas.text(line.words, x: left, width: box.maxX - left, middle: line.middle, color: Ink.barMuted)
                    continue
                }
                canvas.text(event.when, x: left, width: whens, middle: line.middle, color: event.isThread ? Ink.buddyWaitingWord : Ink.buddySchedule)
                let start = left + whens + AlertLayout.whenGap
                canvas.text(line.words, x: start, width: box.maxX - start, middle: line.middle)
            }
        }
    }
}
