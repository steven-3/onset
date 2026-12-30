import AppKit
import InflectCore

/// What a model filled in by itself: large numbers, rows, a table, bars, amounts over time, steps, a few things beside each
/// other or a checklist, and the widgets that it puts together (`ShowWidget`). Nothing here opens anything.
struct BoardParts: ShownParts {
    typealias Bar = DesignTokens.Bar
    /// Where the parts stand is found once, from top to bottom, and each is kept as what draws it.
    private(set) var marks: [(ShowLayout.Canvas) -> Void] = []
    var y: CGFloat
    /// What the part that is added now has for itself. Its height counts for nothing.
    var box: CGRect
    var isLarge: Bool
    var bottom: CGFloat { y }
    var spots: [ShowLayout.Spot] { [] }
    private(set) var spoken: String

    /// `column` is as wide as the words of the card, and `wide` as the card.
    init(_ board: FfiShownBoard, column: CGRect, wide: CGRect) {
        box = board.size == .large || board.blocks.contains { $0.shape.isWide } ? wide : column
        y = box.minY
        isLarge = board.size == .large
        spoken = board.label
        let empty = self
        // What would end below the screen is left out, from the end on.
        for count in (1...max(1, board.blocks.count)).reversed() {
            self = empty
            if !board.title.isEmpty {
                words(board.title, x: box.minX, width: box.width, font: ShowType.strong, most: 2)
                y += Space.tight
            }
            add(below: Array(board.blocks.prefix(count)), gap: Space.row)
            let left = (board.left ?? 0) + board.blocks.count - count
            if left > 0 {
                y += Space.tight
                words(widgetLeft(count: UInt64(left)), x: box.minX, width: box.width, font: ShowType.small, color: Ink.barMuted)
            }
            if y - box.minY <= Bar.showMost { break }
        }
    }

    mutating func add(_ block: FfiShownBoard.Block) {
        switch block.shape {
        case .numbers(let all): add(numbers: all)
        case .rows(let all): add(rows: all)
        case .table(let table): add(table: table)
        case .bars(let all): add(bars: all)
        case .line(let all): add(line: all)
        case .steps(let all): add(steps: all)
        case .compare(let all): add(sides: all)
        case .checks(let all): add(checks: all)
        case .group(let group): add(group: group)
        case .chart(let chart): add(chart: chart)
        case .pie(let all): add(pie: all)
        case .rings(let all): add(rings: all)
        case .month(let month): add(month: month)
        case .week(let week): add(week: week)
        case .heat(let heat): add(heat: heat)
        case .text(let text): add(text: text)
        case .tags(let all): add(tags: all)
        case .rule: rule()
        }
        if !block.note.isEmpty {
            y += Space.tight
            words(block.note, x: box.minX, width: box.width, font: ShowType.small, color: Ink.barMuted, most: 2)
        }
    }

    mutating func mark(_ draw: @escaping (ShowLayout.Canvas) -> Void) { marks.append(draw) }

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        for mark in marks { mark(canvas) }
    }

    // MARK: Parts

    static func height(_ font: NSFont) -> CGFloat {
        font.pointSize <= TypeSize.small ? Bar.alertRow : font.pointSize <= TypeSize.label ? Bar.showLine : DesignTokens.TypeSize.linePage
    }

    mutating func text(_ words: String, x: CGFloat, width: CGFloat, middle: CGFloat, font: NSFont = ShowType.line, color: NSColor = Ink.barText,
                               align: NSTextAlignment = .left) {
        marks.append { $0.text(words, x: x, width: width, middle: middle, font: font, color: color, align: align) }
    }

    /// Lines from `y` on, which ends below them.
    mutating func words(_ words: String, x: CGFloat, width: CGFloat, font: NSFont = ShowType.line, color: NSColor = Ink.barText, most: Int = 1) {
        let row = Self.height(font)
        let lines = ShowType.lines(words, width: width, font: font, most: most)
        // Without words it still keeps its place.
        for line in lines.isEmpty ? [""] : lines {
            text(line, x: x, width: width, middle: y + row / 2, font: font, color: color)
            y += row
        }
    }

    mutating func fill(_ frame: CGRect, _ color: NSColor, radius: CGFloat = 0) {
        marks.append { $0.fill(frame, color, radius: radius) }
    }

    mutating func symbol(_ name: String, at center: CGPoint, fit: CGFloat, color: NSColor) {
        marks.append { $0.symbol(name, at: center, fit: fit, color: color) }
    }

    /// The check mark behind a label that is recommended.
    private mutating func pick(after label: String, x: CGFloat, width: CGFloat, middle: CGFloat, font: NSFont) {
        let end = x + min(width - Space.card, ceil(PillView.measure(label, font)))
        symbol("checkmark.circle.fill", at: CGPoint(x: end + Space.tight + Space.gap / 2, y: middle), fit: Space.gap, color: Ink.bloodBright)
    }
    /// What it takes of the line.
    private static let pickWidth = Space.tight + Space.gap

    static func widest(_ words: [String], _ font: NSFont = ShowType.line) -> CGFloat { words.map { ceil(PillView.measure($0, font)) }.max() ?? 0 }

    // MARK: Numbers and rows

    private mutating func add(numbers all: [FfiShownBoard.Item]) {
        let gap = Space.row, width = (box.width - CGFloat(all.count - 1) * gap) / CGFloat(all.count)
        // One size for all of them, so that none looks more important.
        let font = Self.widest(all.map(\.value), ShowType.large) <= width ? ShowType.large : ShowType.figure
        let hasLabels = all.contains { !$0.label.isEmpty }, top = y
        var end = y
        for (index, item) in all.enumerated() {
            let x = box.minX + CGFloat(index) * (width + gap)
            y = top
            let icon = item.icon == nil ? 0 : Space.gap + Space.tight
            if let name = item.icon { symbol(name, at: CGPoint(x: x + Space.gap / 2, y: y + Bar.alertRow / 2), fit: Space.gap, color: Ink.bloodBright) }
            if hasLabels || icon > 0 { words(item.label, x: x + icon, width: width - icon, font: ShowType.small, color: Ink.barMuted) }
            words(item.value, x: x, width: width, font: font)
            let arrow = item.trend == nil || item.note.isEmpty ? 0 : Space.inset + Space.unit
            if arrow > 0 { symbol(item.trend == .up ? "arrow.up" : "arrow.down", at: CGPoint(x: x + Space.inset / 2, y: y + Bar.alertRow / 2), fit: Space.inset, color: Ink.barText) }
            if !item.note.isEmpty { words(item.note, x: x + arrow, width: width - arrow, font: ShowType.small, color: Ink.barMuted, most: 2) }
            end = max(end, y)
        }
        y = end
    }

    /// The hairline between two rows.
    mutating func rule() { fill(CGRect(x: box.minX, y: y, width: box.width, height: Space.hairline), Ink.barControl) }

    private mutating func add(rows all: [FfiShownBoard.Item]) {
        let values = min(box.width / 2, Self.widest(all.map(\.value), ShowType.strong))
        let pad = (Bar.showRow - Bar.showLine) / 2
        for (index, item) in all.enumerated() {
            if index > 0 { rule() }
            y += pad
            let width = box.width - values - (values > 0 ? Space.row : 0), middle = y + Bar.showLine / 2
            let font = item.isPicked ? ShowType.strong : ShowType.line
            text(item.value, x: box.maxX - values, width: values, middle: middle, font: item.isPicked ? ShowType.strong : ShowType.line, align: .right)
            // A row without a note may have a second line for its label.
            if item.isPicked { pick(after: item.label, x: box.minX, width: width - Self.pickWidth, middle: middle, font: font) }
            words(item.label, x: box.minX, width: width - (item.isPicked ? Self.pickWidth : 0), font: font, most: item.note.isEmpty && !item.isPicked ? 2 : 1)
            if !item.note.isEmpty { words(item.note, x: box.minX, width: width, font: ShowType.small, color: Ink.barMuted, most: 2) }
            y += pad
        }
    }

    // MARK: Table

    private mutating func add(table: FfiShownBoard.Table) {
        let count = table.heads.count, gap = Space.row, room = box.width - CGFloat(count - 1) * gap
        let picked = table.rows.contains(where: \.isPicked)
        var widths = table.heads.indices.map { column in
            max(Self.widest([table.heads[column].name], ShowType.small),
                Self.widest(table.rows.map { $0.cells[column] }, picked ? ShowType.strong : ShowType.line)) + (column == 0 && picked ? Self.pickWidth : 0)
        }
        var over = widths.reduce(0, +) - room
        // The widest give way first, and their words go on in a second line.
        while over > 0.5, let widest = widths.max() {
            let wide = widths.indices.filter { widths[$0] > widest - 0.5 }
            let next = widths.filter { $0 <= widest - 0.5 }.max() ?? 0
            let less = min(widest - next, over / CGFloat(wide.count))
            for column in wide { widths[column] -= less }
            over -= less * CGFloat(wide.count)
        }
        // What is left over goes to the names, so that the amounts stand at the edge.
        if over < 0 { widths[0] -= over }
        let starts = widths.indices.map { box.minX + widths[..<$0].reduce(0, +) + CGFloat($0) * gap }
        if table.heads.contains(where: { !$0.name.isEmpty }) {
            for column in 0..<count {
                text(table.heads[column].name, x: starts[column], width: widths[column], middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted,
                     align: table.heads[column].isAmount ? .right : .left)
            }
            y += Bar.alertRow + Space.unit
        }
        let pad = (Bar.showRow - Bar.showLine) / 2
        for (index, row) in table.rows.enumerated() {
            if index > 0 || table.heads.contains(where: { !$0.name.isEmpty }) { rule() }
            let top = y + pad, font = row.isPicked ? ShowType.strong : ShowType.line
            var end = top
            for column in 0..<count {
                let mark = row.isPicked && column == 0
                let width = widths[column] - (mark ? Self.pickWidth : 0)
                let lines = ShowType.lines(row.cells[column], width: width, font: font, most: 2)
                for (index, line) in lines.enumerated() {
                    text(line, x: starts[column], width: width, middle: top + (CGFloat(index) + 0.5) * Bar.showLine, font: font,
                         align: table.heads[column].isAmount ? .right : .left)
                }
                if mark, let last = lines.last { pick(after: last, x: starts[0], width: width, middle: top + (CGFloat(lines.count) - 0.5) * Bar.showLine, font: font) }
                end = max(end, top + CGFloat(max(1, lines.count)) * Bar.showLine)
            }
            y = end + pad
        }
    }

    // MARK: Amounts

    private mutating func add(bars all: [FfiShownBoard.Bar]) {
        let picked = all.contains(where: \.isPicked), font = picked ? ShowType.strong : ShowType.line
        let names = min(box.width * 0.4, Self.widest(all.map(\.label), font)), values = min(box.width * 0.3, Self.widest(all.map(\.value), font))
        let start = box.minX + names + (names > 0 ? Space.gap : 0), room = box.maxX - values - Space.gap - start
        for bar in all {
            let middle = y + Space.section / 2, font = bar.isPicked ? ShowType.strong : ShowType.line
            text(bar.label, x: box.minX, width: names, middle: middle, font: font)
            text(bar.value, x: box.maxX - values, width: values, middle: middle, font: font, align: .right)
            let track = CGRect(x: start, y: middle - Bar.showBar / 2, width: room, height: Bar.showBar)
            fill(track, Ink.barControl, radius: Bar.showBar / 2)
            if bar.share > 0 {
                // Never narrower than it is high, or its ends would not be round.
                let part = CGRect(x: start, y: track.minY, width: max(Bar.showBar, room * min(1, bar.share)), height: Bar.showBar), isQuiet = picked && !bar.isPicked
                marks.append { $0.fill(part, look: .lying(share: min(1, bar.share), isQuiet: isQuiet), plain: isQuiet ? Ink.bloodDeep : Ink.blood, radius: Bar.showBar / 2) }
            }
            y += Space.section
        }
    }

    /// The hill of the weather: its upper edge is the amount, and not from zero on, so the lowest and the highest have their numbers.
    private mutating func add(line all: [FfiShownBoard.Point]) {
        let hill = CGRect(x: box.minX, y: y + Bar.showLine, width: box.width, height: large(Bar.showHill))
        let heights = all.map(\.height), column = hill.width / CGFloat(all.count)
        func center(_ index: Int) -> CGFloat { hill.minX + (CGFloat(index) + 0.5) * column }
        func top(_ index: Int) -> CGFloat { hill.minY + (1 - Hill.share(heights[index])) * hill.height }
        if let image = Hill.image(heights, width: hill.width, height: hill.height) {
            marks.append { $0.dots(image, in: hill) }
        } else {
            let points = all.indices.map { CGPoint(x: center($0), y: top($0)) }
            marks.append { $0.path(points, color: Ink.bloodBright) }
        }
        /// Those of `order` that do not touch one before them.
        func placed(_ order: [Int], _ words: KeyPath<FfiShownBoard.Point, String>) -> [(index: Int, x: CGFloat, width: CGFloat)] {
            var taken: [(index: Int, x: CGFloat, width: CGFloat)] = []
            for index in order where !all[index][keyPath: words].isEmpty && !taken.contains(where: { $0.index == index }) {
                let width = ceil(PillView.measure(all[index][keyPath: words], ShowType.small)) + 1
                let x = min(max(box.minX, center(index) - width / 2), box.maxX - width)
                if taken.allSatisfy({ x > $0.x + $0.width + Space.small || x + width + Space.small < $0.x }) { taken.append((index, x, width)) }
            }
            return taken
        }
        let last = all.count - 1
        let ends = [heights.firstIndex(of: 1) ?? last, heights.lastIndex(of: 0) ?? 0, last, 0]
        for it in placed(ends + (all.count <= 8 ? Array(all.indices) : []), \.value) {
            text(all[it.index].value, x: it.x, width: it.width, middle: top(it.index) - Space.inset, font: ShowType.small)
        }
        y = hill.maxY + Space.unit
        guard all.contains(where: { !$0.label.isEmpty }) else { return }
        // The first and the last, and between them as many at even distances as there is room for.
        let step = [1, 2, 3, 5, 7, 10].first { step in
            let some = stride(from: 0, through: last, by: step).map { $0 }
            return placed(some, \.label).count == some.count
        } ?? last
        for it in placed([0, last] + stride(from: 0, through: last, by: max(1, step)), \.label) {
            text(all[it.index].label, x: it.x, width: it.width, middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted)
        }
        y += Bar.alertRow
    }

    // MARK: Steps and checks

    private mutating func add(steps all: [FfiShownBoard.Step]) {
        let dot = Bar.dot, rail = box.minX + dot / 2, left = box.minX + dot + Space.gap
        let whens = min(box.width * 0.35, Self.widest(all.map(\.when)))
        let start = left + (whens > 0 ? whens + AlertLayout.whenGap : 0), told = all.contains { $0.state != .next }
        var before: CGFloat?
        for (index, step) in all.enumerated() {
            if index > 0 { y += Space.small }
            let middle = y + Bar.showLine / 2
            if let before {
                fill(CGRect(x: rail - Space.hairline / 2, y: before + dot / 2 + Space.unit, width: Space.hairline, height: middle - before - dot - 2 * Space.unit),
                     Ink.barMuted.withAlphaComponent(0.45))
            }
            before = middle
            let mark = CGRect(x: rail - dot / 2, y: middle - dot / 2, width: dot, height: dot)
            switch step.state {
            // Nobody said how far it is, so all of them look alike.
            case _ where !told, .now: fill(mark, Ink.blood, radius: dot / 2)
            case .done: symbol("checkmark", at: CGPoint(x: rail, y: middle), fit: dot + Space.optical, color: Ink.bloodBright)
            case .next: marks.append { $0.ring(mark, color: Ink.barMuted) }
            }
            text(step.when, x: left, width: whens, middle: middle, color: Ink.buddySchedule)
            words(step.label, x: start, width: box.maxX - start, font: step.state == .now ? ShowType.strong : ShowType.line, color: step.state == .done ? Ink.barMuted : Ink.barText, most: 2)
            if !step.note.isEmpty { words(step.note, x: start, width: box.maxX - start, font: ShowType.small, color: Ink.barMuted, most: 2) }
        }
    }

    private mutating func add(checks all: [FfiShownBoard.Check]) {
        let mark = Bar.buddyRowSource, start = box.minX + mark + Space.small
        for (index, check) in all.enumerated() {
            if index > 0 { y += Space.unit }
            symbol(check.isDone ? "checkmark.circle.fill" : "circle", at: CGPoint(x: box.minX + mark / 2, y: y + Bar.showLine / 2), fit: mark, color: check.isDone ? Ink.bloodBright : Ink.barMuted)
            words(check.label, x: start, width: box.maxX - start, color: check.isDone ? Ink.barMuted : Ink.barText, most: 2)
        }
    }

    // MARK: Beside each other

    private mutating func add(sides all: [FfiShownBoard.Side]) {
        let gap = Space.row, width = (box.width - CGFloat(all.count - 1) * gap) / CGFloat(all.count)
        let left = box.minX
        func x(_ index: Int) -> CGFloat { left + CGFloat(index) * (width + gap) }
        for (index, side) in all.enumerated() {
            fill(CGRect(x: x(index), y: y, width: width, height: Bar.showRule), side.isPicked ? Ink.blood : Ink.barControlHover, radius: Bar.showRule / 2)
        }
        y += Bar.showRule + Space.small
        across(all, x) { parts, side, x in
            let room = width - (side.isPicked ? Self.pickWidth : 0)
            let lines = ShowType.lines(side.label, width: room, font: ShowType.strong, most: 2)
            parts.words(side.label, x: x, width: room, font: ShowType.strong, most: 2)
            if side.isPicked, let last = lines.last { parts.pick(after: last, x: x, width: room, middle: parts.y - Bar.showLine / 2, font: ShowType.strong) }
        }
        if all.contains(where: { !$0.value.isEmpty }) {
            let font = Self.widest(all.map(\.value), ShowType.figure) <= width ? ShowType.figure : ShowType.strong
            across(all, x) { parts, side, x in parts.words(side.value, x: x, width: width, font: font) }
        }
        across(all, x) { parts, side, x in
            for point in side.points { parts.words(point, x: x, width: width, font: ShowType.small, color: Ink.barMuted, most: 2) }
        }
    }

    /// The same part of each, all as high as the highest.
    private mutating func across(_ all: [FfiShownBoard.Side], _ x: (Int) -> CGFloat, _ add: (inout BoardParts, FfiShownBoard.Side, CGFloat) -> Void) {
        let top = y
        var end = top
        for (index, side) in all.enumerated() {
            y = top
            add(&self, side, x(index))
            end = max(end, y)
        }
        y = end
    }
}

extension FfiShownBoard.Shape {
    /// It takes the whole card and not only the column of its words.
    var isWide: Bool {
        switch self {
        case .table(let table): table.heads.count > 2
        case .compare(let sides): sides.count > 2
        case .group, .week: true
        case .chart(let chart): chart.labels.count * (chart.kind == .columns ? chart.series.count : 1) > 8
        case .heat(let heat): heat.columns.count > 20
        default: false
        }
    }
}
