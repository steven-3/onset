import AppKit
import InflectCore

/// The parts that a model puts together into a widget: groups, charts with several series, rings, a pie, a month, a week by
/// hours, a grid of amounts, text and tags. Each takes the width that it gets and no more, and says how much it needs, so
/// that a row which is too narrow for its parts puts them below each other.
extension BoardParts {
    private typealias Shape = FfiShownBoard.Shape

    func large(_ length: CGFloat) -> CGFloat { isLarge ? round(length * 1.5) : length }

    // MARK: Groups

    /// One after the other, with a little less around a line between them.
    mutating func add(below parts: [FfiShownBoard.Block], gap: CGFloat) {
        for (index, part) in parts.enumerated() {
            if index > 0 { y += part.shape.isWords && parts[index - 1].shape.isWords ? Space.unit : part.shape.isTitled(by: parts[index - 1].shape) ? Space.tight : gap }
            add(part)
        }
    }

    mutating func add(group: FfiShownBoard.Group) {
        switch group.flow {
        case .column: add(below: group.parts, gap: Space.gap)
        case .row: add(row: group.parts)
        case .grid:
            let widest = group.parts.map { least($0.shape) }.max() ?? 0
            // Three beside each other only when no line stays half empty.
            func fits(_ count: Int) -> Bool { CGFloat(count) * (widest + Space.row) - Space.row <= box.width }
            let columns = group.parts.count % 3 == 0 && fits(3) ? 3 : fits(2) ? 2 : 1
            let width = (box.width - CGFloat(columns - 1) * Space.row) / CGFloat(columns)
            for start in stride(from: 0, to: group.parts.count, by: columns) {
                if start > 0 { y += Space.row }
                add(line: Array(group.parts[start..<min(start + columns, group.parts.count)]), widths: Array(repeating: width, count: columns))
            }
        }
    }

    /// As many beside each other as there is room for, then the next ones below them.
    private mutating func add(row parts: [FfiShownBoard.Block]) {
        var lines: [[FfiShownBoard.Block]] = [[]], used: CGFloat = 0
        for part in parts {
            let need = least(part.shape)
            if !(lines.last?.isEmpty ?? true), used + Space.row + need > box.width {
                lines.append([])
                used = 0
            }
            used += (lines.last?.isEmpty ?? true ? 0 : Space.row) + need
            lines[lines.count - 1].append(part)
        }
        for (index, all) in lines.enumerated() {
            // A line between two things that no longer stand beside each other.
            let line = all.count > 1 ? all : all.filter { $0.shape != .rule }
            guard !line.isEmpty else { continue }
            if index > 0 { y += Space.row }
            add(line: line, widths: widths(line))
        }
    }

    /// Each gets what it needs. The rest goes to those that can use it, and to all when nobody can.
    private func widths(_ line: [FfiShownBoard.Block]) -> [CGFloat] {
        var widths = line.map { min(least($0.shape), box.width) }
        let most = line.map { self.most($0.shape) }
        var rest = box.width - CGFloat(line.count - 1) * Space.row - widths.reduce(0, +)
        while rest > 0.5 {
            let open = widths.indices.filter { widths[$0] < most[$0] - 0.5 }
            guard !open.isEmpty else { break }
            let each = rest / CGFloat(open.count)
            for index in open {
                let more = min(each, most[index] - widths[index])
                widths[index] += more
                rest -= more
            }
        }
        let shared = line.indices.filter { line[$0].shape != .rule }
        if rest > 0.5 { for index in shared { widths[index] += rest / CGFloat(shared.count) } }
        return widths
    }

    /// Beside each other. What is not as high as the highest stands in its middle when it is a picture or a few words.
    private mutating func add(line parts: [FfiShownBoard.Block], widths: [CGFloat]) {
        let whole = box, top = y
        var x = box.minX, heights: [CGFloat] = [], places: [CGRect] = []
        for (index, part) in parts.enumerated() {
            places.append(CGRect(x: x, y: top, width: widths[index], height: 0))
            var trial = self
            trial.box = places[index]
            if part.shape != .rule { trial.add(part) }
            heights.append(trial.y - top)
            x += widths[index] + Space.row
        }
        let height = heights.max() ?? 0
        for (index, part) in parts.enumerated() {
            if part.shape == .rule {
                fill(CGRect(x: places[index].midX, y: top, width: Space.hairline, height: height), Ink.barControl)
                continue
            }
            box = places[index]
            y = top + (part.shape.isCentered ? round((height - heights[index]) / 2) : 0)
            add(part)
        }
        (box, y) = (whole, top + height)
    }

    /// The least width that a part needs to be read.
    private func least(_ shape: FfiShownBoard.Shape) -> CGFloat {
        switch shape {
        case .numbers(let all):
            let each = max(Bar.showRing, min(Bar.showLeast, Self.widest(all.map(\.value), ShowType.figure)))
            return CGFloat(all.count) * each + CGFloat(all.count - 1) * Space.row
        case .rows, .bars, .checks, .steps, .chart, .line, .text: return shape.isWords ? min(Bar.showLeast, wordsWidth(shape)) : Bar.showLeast
        case .table(let table): return CGFloat(table.heads.count) * Bar.showRing
        case .compare(let sides): return CGFloat(sides.count) * Bar.showPie
        case .pie: return large(Bar.showPie)
        case .rings(let all): return CGFloat(all.count) * large(Bar.showRing) + CGFloat(all.count - 1) * Space.gap
        case .month: return 7 * Space.section
        case .week(let week): return CGFloat(week.days.count) * Space.group + Space.group
        case .heat(let heat): return min(heatNames(heat) + CGFloat(heat.columns.count) * Space.small, box.width)
        case .tags(let all): return min(Bar.showLeast, all.map(tag).max() ?? 0)
        case .rule: return Space.hairline
        case .group(let group):
            let all = group.parts.map { least($0.shape) }
            return all.max() ?? 0
        }
    }

    /// More does nothing for it.
    private func most(_ shape: FfiShownBoard.Shape) -> CGFloat {
        switch shape {
        case .rings(let all): CGFloat(all.count) * (large(Bar.showRing) + Space.section) + CGFloat(all.count - 1) * Space.gap
        case .month(let month) where month.marks.allSatisfy(\.label.isEmpty): 7 * large(Bar.showDate)
        case .rule: Space.hairline
        case .group(let group) where group.flow == .column: group.parts.map { most($0.shape) }.max() ?? .infinity
        default: .infinity
        }
    }

    private func wordsWidth(_ shape: FfiShownBoard.Shape) -> CGFloat {
        guard case .text(let text) = shape else { return 0 }
        return Self.widest([text.text], Self.font(text.role)) + (text.icon == nil ? 0 : Space.section)
    }

    // MARK: Words

    private static func font(_ role: FfiShownBoard.Text.Role) -> NSFont {
        switch role {
        case .title: ShowType.strong
        case .big: ShowType.large
        case .body: ShowType.line
        case .quiet: ShowType.small
        }
    }

    mutating func add(text: FfiShownBoard.Text) {
        var font = Self.font(text.role)
        let isBig = text.role == .big
        let size = isBig ? Space.menu : Bar.buddyRowSource, indent = text.icon == nil ? 0 : size + Space.small
        if isBig, Self.widest([text.text], font) > box.width - indent { font = ShowType.figure }
        let color = text.isAccent ? Ink.bloodBright : text.role == .quiet ? Ink.barMuted : Ink.barText
        if let name = text.icon { symbol(name, at: CGPoint(x: box.minX + size / 2, y: y + Self.height(font) / 2), fit: size, color: Ink.bloodBright) }
        words(text.text, x: box.minX + indent, width: box.width - indent, font: font, color: color, most: isBig ? 1 : 4)
    }

    private func tag(_ words: String) -> CGFloat { ceil(PillView.measure(words, ShowType.small)) + 2 * Space.inset }

    mutating func add(tags all: [String]) {
        var x = box.minX
        for words in all {
            let width = min(tag(words), box.width)
            if x > box.minX, x + width > box.maxX {
                x = box.minX
                y += Bar.showTag + Space.tight
            }
            fill(CGRect(x: x, y: y, width: width, height: Bar.showTag), Ink.barControl, radius: Bar.showTag / 2)
            text(words, x: x + Space.inset, width: width - 2 * Space.inset + 1, middle: y + Bar.showTag / 2, font: ShowType.small)
            x += width + Space.tight
        }
        y += Bar.showTag
    }

    // MARK: Parts of a whole

    /// The name of each series with its mark, on as many lines as it takes.
    private mutating func names(_ all: [String]) {
        let mark = Space.small
        var x = box.minX
        for (index, name) in all.enumerated() {
            let width = min(box.width, mark + Space.tight + ceil(PillView.measure(name, ShowType.small)) + 1)
            if x > box.minX, x + width > box.maxX {
                x = box.minX
                y += Bar.alertRow
            }
            swatch(index, x: x, middle: y + Bar.alertRow / 2)
            text(name, x: x + mark + Space.tight, width: width - mark - Space.tight, middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted)
            x += width + Space.row
        }
        y += Bar.alertRow
    }

    private mutating func swatch(_ index: Int, x: CGFloat, middle: CGFloat) {
        fill(CGRect(x: x, y: middle - Space.small / 2, width: Space.small, height: Space.small), Dots.inks(index).full, radius: Space.optical)
    }

    mutating func add(pie all: [FfiShownBoard.Slice]) {
        let size = large(Bar.showPie), isBeside = box.width >= size + Space.menu + Bar.showLeast, top = y
        let center = CGPoint(x: isBeside ? box.minX + size / 2 : box.midX, y: y + size / 2)
        // The gap between two parts, as a part of the way around.
        let gap = all.count > 1 ? Double(Space.optical / (.pi * (size - Bar.showStroke * 2))) : 0
        var from = 0.0
        for (index, slice) in all.enumerated() {
            let (start, end) = (from + gap / 2, max(from + gap / 2, from + slice.share - gap / 2)), color = Dots.inks(index).full
            mark { $0.arc(center, radius: size / 2, from: start, to: max(end, start + 0.004), width: Bar.showStroke * 2, look: .standing(index), plain: color) }
            from += slice.share
        }
        let names = CGRect(x: isBeside ? box.minX + size + Space.menu : box.minX, y: 0, width: isBeside ? box.width - size - Space.menu : box.width, height: 0)
        let height = CGFloat(all.count) * Bar.showLine
        y = isBeside ? top + max(0, (size - height) / 2) : top + size + Space.small
        let values = min(names.width / 2, Self.widest(all.map(\.value))), percents = Self.widest(all.map(\.percent), ShowType.small)
        // A narrow one leaves the percents out before it cuts the names.
        let hasPercents = percents > 0 && names.width - values - percents - 2 * Space.inset > Bar.showLeast / 2
        for (index, slice) in all.enumerated() {
            let middle = y + Bar.showLine / 2, start = names.minX + Space.small + Space.small
            swatch(index, x: names.minX, middle: middle)
            var end = names.maxX
            if hasPercents {
                text(slice.percent, x: end - percents, width: percents, middle: middle, font: ShowType.small, color: Ink.barMuted, align: .right)
                end -= percents + Space.inset
            }
            text(slice.value, x: end - values, width: values, middle: middle, align: .right)
            text(slice.label, x: start, width: end - values - (values > 0 ? Space.inset : 0) - start, middle: middle)
            y += Bar.showLine
        }
        y = max(y, top + size)
    }

    mutating func add(rings all: [FfiShownBoard.Ring]) {
        let size = large(Bar.showRing), gap = Space.gap, top = y, stroke = Bar.showStroke
        // One alone has its words beside it.
        if all.count == 1, let ring = all.first, box.width >= size + Space.row + Bar.showLeast + Space.section {
            draw(ring, in: CGRect(x: box.minX, y: y, width: size, height: size), stroke: stroke)
            let x = box.minX + size + Space.row, width = box.maxX - x
            let height = (ring.label.isEmpty ? 0 : Bar.alertRow) + DesignTokens.TypeSize.linePage + (ring.goal.isEmpty ? 0 : Bar.alertRow)
            y = top + (size - height) / 2
            if !ring.label.isEmpty { words(ring.label, x: x, width: width, font: ShowType.small, color: Ink.barMuted) }
            words(ring.value, x: x, width: width, font: ShowType.figure)
            if !ring.goal.isEmpty { words(ring.goal, x: x, width: width, font: ShowType.small, color: Ink.barMuted) }
            y = max(y, top + size)
            return
        }
        let width = (box.width - CGFloat(all.count - 1) * gap) / CGFloat(all.count)
        // Inside when all of them fit, so that no two look different.
        let isInside = Self.widest(all.map(\.value), ShowType.strong) <= size - 2 * stroke - Space.small
        var end = top
        for (index, ring) in all.enumerated() {
            let x = box.minX + CGFloat(index) * (width + gap)
            let frame = CGRect(x: x + (width - size) / 2, y: top, width: size, height: size)
            draw(ring, in: frame, stroke: stroke)
            if isInside { text(ring.value, x: frame.minX, width: size, middle: frame.midY, font: ShowType.strong, align: .center) }
            y = frame.maxY + Space.tight
            for (words, font, color) in [(isInside ? "" : ring.value, ShowType.strong, Ink.barText), (ring.label, ShowType.small, Ink.barText), (ring.goal, ShowType.small, Ink.barMuted)] where !words.isEmpty {
                for line in ShowType.lines(words, width: width, font: font, most: words == ring.label ? 2 : 1) {
                    text(line, x: x, width: width, middle: y + Self.height(font) / 2, font: font, color: color, align: .center)
                    y += Self.height(font)
                }
            }
            end = max(end, y)
        }
        y = end
    }

    private mutating func draw(_ ring: FfiShownBoard.Ring, in frame: CGRect, stroke: CGFloat) {
        let center = CGPoint(x: frame.midX, y: frame.midY), radius = frame.width / 2
        mark { $0.arc(center, radius: radius, from: 0, to: 1, width: stroke, color: Ink.barControl) }
        if ring.share > 0 { mark { $0.arc(center, radius: radius, from: 0, to: min(1, ring.share), width: stroke, look: .turning(to: min(1, ring.share)), plain: Ink.blood, isRound: true) } }
    }

    // MARK: Charts

    /// Words in a line that do not touch each other: those of the first in `order` win.
    private func placed(_ order: [Int], _ words: [String], _ center: (Int) -> CGFloat) -> [(index: Int, x: CGFloat, width: CGFloat)] {
        var taken: [(index: Int, x: CGFloat, width: CGFloat)] = []
        for index in order where !words[index].isEmpty && !taken.contains(where: { $0.index == index }) {
            let width = min(box.width, ceil(PillView.measure(words[index], ShowType.small)) + 1)
            let x = min(max(box.minX, center(index) - width / 2), box.maxX - width)
            if taken.allSatisfy({ x > $0.x + $0.width + Space.small || x + width + Space.small < $0.x }) { taken.append((index, x, width)) }
        }
        return taken
    }

    /// The names below a chart. When there is no room for all, those at even distances.
    private mutating func axis(_ labels: [String], column: CGFloat, center: (Int) -> CGFloat) {
        guard labels.contains(where: { !$0.isEmpty }) else { return }
        y += Space.unit
        let last = labels.count - 1
        // A few long names take two lines before one of them goes.
        let isTight = labels.count <= 6 && placed(Array(labels.indices), labels, center).count < labels.count
        if isTight {
            var most = 1
            for (index, label) in labels.enumerated() {
                let lines = ShowType.lines(label, width: column - Space.unit, font: ShowType.small, most: 2)
                for (row, line) in lines.enumerated() {
                    text(line, x: center(index) - column / 2 + Space.optical, width: column - Space.unit, middle: y + (CGFloat(row) + 0.5) * Bar.alertRow, font: ShowType.small,
                         color: Ink.barMuted, align: .center)
                }
                most = max(most, lines.count)
            }
            y += CGFloat(most) * Bar.alertRow
            return
        }
        let step = [1, 2, 3, 5, 7, 10].first { step in
            let some = Array(stride(from: 0, through: last, by: step))
            return placed(some, labels, center).count == some.filter { !labels[$0].isEmpty }.count
        } ?? max(1, last)
        for it in placed(Array(stride(from: 0, through: last, by: step)), labels, center) {
            text(labels[it.index], x: it.x, width: it.width, middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted)
        }
        y += Bar.alertRow
    }

    mutating func add(chart: FfiShownBoard.Chart) {
        if chart.series.count > 1 {
            names(chart.series.map(\.name))
            y += Space.small
        }
        let plot = CGRect(x: box.minX, y: y + Bar.alertRow, width: box.width, height: large(Bar.showChart))
        let column = plot.width / CGFloat(max(1, chart.labels.count))
        func center(_ index: Int) -> CGFloat { plot.minX + (CGFloat(index) + 0.5) * column }
        if chart.kind == .lines { lines(chart, in: plot, center: center) } else { columns(chart, in: plot, column: column, center: center) }
        fill(CGRect(x: plot.minX, y: plot.maxY, width: plot.width, height: Space.hairline), Ink.barControlHover)
        y = plot.maxY + Space.hairline
        axis(chart.labels, column: column, center: center)
    }

    private mutating func columns(_ chart: FfiShownBoard.Chart, in plot: CGRect, column: CGFloat, center: (Int) -> CGFloat) {
        let isStacked = chart.kind == .stacked, beside = isStacked ? 1 : chart.series.count
        let gap = Space.optical, width = max(Space.optical, min(Bar.showColumn, (column - Space.tight) / CGFloat(beside) - gap))
        var tops = [CGFloat](repeating: plot.maxY, count: chart.labels.count)
        for index in chart.labels.indices {
            let start = center(index) - (CGFloat(beside) * (width + gap) - gap) / 2
            // The upper end of a stack is round, whichever part that is.
            let highest = chart.series.lastIndex { $0.heights[index] > 0 }
            for (place, one) in chart.series.enumerated() where one.heights[index] > 0 {
                let height = max(Space.optical, plot.height * min(1, one.heights[index]))
                let x = isStacked ? center(index) - width / 2 : start + CGFloat(place) * (width + gap)
                let bottom = isStacked ? tops[index] : plot.maxY
                let isLow = isStacked && bottom < plot.maxY
                let frame = CGRect(x: x, y: bottom - height, width: width, height: max(Space.hairline, height - (isLow ? gap : 0)))
                let color = Dots.inks(place).full
                let look: Dots.Look = chart.series.count == 1 ? .hot(share: min(1, one.heights[index])) : .standing(place), radius = isStacked && place != highest ? 0 : Space.unit
                mark { $0.column(frame, look: look, plain: color, radius: radius) }
                tops[index] = isStacked ? frame.minY : min(tops[index], frame.minY)
            }
        }
        // Bars beside each other have theirs when each stands over its own, else only the highest.
        if !isStacked, beside > 1, Self.widest(chart.series.flatMap(\.values), ShowType.small) <= width + gap {
            for index in chart.labels.indices {
                let start = center(index) - (CGFloat(beside) * (width + gap) - gap) / 2
                for (place, one) in chart.series.enumerated() where !one.values[index].isEmpty {
                    let height = max(one.heights[index] > 0 ? Space.optical : 0, plot.height * min(1, one.heights[index]))
                    text(one.values[index], x: start + CGFloat(place) * (width + gap) - gap, width: width + 2 * gap, middle: plot.maxY - height - Space.inset, font: ShowType.small, align: .center)
                }
            }
            return
        }
        // The amounts of single bars and of whole stacks.
        let amounts = isStacked ? chart.totals ?? [] : beside == 1 ? chart.series[0].values : chart.labels.indices.map { index in
            chart.series.first { $0.heights[index] >= 1 }?.values[index] ?? ""
        }
        guard amounts.count == chart.labels.count else { return }
        let highest = tops.indices.min { tops[$0] < tops[$1] } ?? 0, all = Array(amounts.indices)
        let fits = placed(all, amounts, center)
        let shown = fits.count == amounts.filter { !$0.isEmpty }.count ? fits : placed([highest, amounts.count - 1, 0], amounts, center)
        for it in shown where tops[it.index] < plot.maxY || beside == 1 {
            text(amounts[it.index], x: it.x, width: it.width, middle: tops[it.index] - Space.inset, font: ShowType.small)
        }
    }

    private mutating func lines(_ chart: FfiShownBoard.Chart, in plot: CGRect, center: (Int) -> CGFloat) {
        let dot = Space.tight, inner = plot.insetBy(dx: 0, dy: dot)
        func point(_ one: FfiShownBoard.Chart.Series, _ index: Int) -> CGPoint { CGPoint(x: center(index), y: inner.maxY - CGFloat(one.heights[index]) * inner.height) }
        for (place, one) in chart.series.enumerated().reversed() {
            let color = Dots.inks(place).full
            var piece: [CGPoint] = []
            for index in chart.labels.indices {
                if !one.values[index].isEmpty { piece.append(point(one, index)) }
                // Where nothing is known the line stops.
                if one.values[index].isEmpty || index == chart.labels.count - 1 {
                    let points = piece
                    if points.count > 1 { mark { $0.path(points, color: color) } }
                    if points.count == 1 { fill(CGRect(x: points[0].x - dot / 2, y: points[0].y - dot / 2, width: dot, height: dot), color, radius: dot / 2) }
                    piece = []
                }
            }
        }
        // The highest and the lowest of each, as long as they touch nothing.
        var taken: [CGRect] = []
        for one in chart.series {
            let known = chart.labels.indices.filter { !one.values[$0].isEmpty }
            guard let high = known.max(by: { one.heights[$0] < one.heights[$1] }), let low = known.min(by: { one.heights[$0] < one.heights[$1] }) else { continue }
            // On the side where it is expected, else on the other.
            for (index, sides) in [(high, [true, false]), (low, [false, true])] {
                let at = point(one, index), width = min(box.width, ceil(PillView.measure(one.values[index], ShowType.small)) + 1)
                let x = min(max(box.minX, at.x - width / 2), box.maxX - width)
                let frames = sides.map { CGRect(x: x, y: $0 ? at.y - Bar.alertRow - Space.optical : at.y + Space.optical, width: width, height: Bar.alertRow) }
                guard let frame = frames.first(where: { frame in
                    frame.maxY <= plot.maxY + Space.hairline && !taken.contains { $0.insetBy(dx: -Space.unit, dy: 0).intersects(frame) } && !crosses(frame, chart, point)
                }) else { continue }
                taken.append(frame)
                text(one.values[index], x: x, width: width, middle: frame.midY, font: ShowType.small)
            }
        }
    }

    /// Whether one of the lines runs through these words.
    private func crosses(_ frame: CGRect, _ chart: FfiShownBoard.Chart, _ point: (FfiShownBoard.Chart.Series, Int) -> CGPoint) -> Bool {
        for one in chart.series {
            for index in chart.labels.indices.dropLast() where !one.values[index].isEmpty && !one.values[index + 1].isEmpty {
                let (from, to) = (point(one, index), point(one, index + 1))
                for step in 0...8 {
                    let part = CGFloat(step) / 8
                    if frame.insetBy(dx: 0, dy: Space.unit).contains(CGPoint(x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part)) { return true }
                }
            }
        }
        return false
    }

    // MARK: Days

    mutating func add(month: FfiShownBoard.Month) {
        let named = month.marks.filter { !$0.label.isEmpty }, cell = min(large(Bar.showDate), box.width / 7), size = 7 * cell, top = y
        let isBeside = !named.isEmpty && box.width >= size + Space.menu + Bar.showLeast
        let left = isBeside || !named.isEmpty ? box.minX : box.minX + (box.width - size) / 2
        words(month.name, x: left, width: isBeside ? size : box.maxX - left, font: ShowType.strong)
        y += Space.unit
        for (index, day) in month.weekdays.enumerated() {
            text(day, x: left + CGFloat(index) * cell, width: cell, middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted, align: .center)
        }
        y += Bar.alertRow
        let first = y, mark = min(cell, Bar.showDate) - Space.optical
        func place(_ day: Int) -> (row: Int, column: Int) { ((day + month.before - 1) / 7, (day + month.before - 1) % 7) }
        func middle(_ row: Int) -> CGFloat { first + (CGFloat(row) + 0.5) * Bar.showDate }
        /// Its color is that of its words beside the month. One without words is blood.
        func order(_ it: FfiShownBoard.Month.Mark) -> Int { it.label.isEmpty ? 0 : named.firstIndex { $0.from == it.from && $0.label == it.label } ?? 0 }
        for it in month.marks where it.to > it.from {
            for row in place(it.from).row...place(it.to).row {
                let from = row == place(it.from).row ? place(it.from).column : 0, to = row == place(it.to).row ? place(it.to).column : 6
                let bar = CGRect(x: left + CGFloat(from) * cell + Space.hairline, y: middle(row) - mark / 2, width: CGFloat(to - from + 1) * cell - Space.optical, height: mark)
                self.mark { $0.fill(bar, look: .ball(order(it)), plain: Dots.inks(order(it)).low, radius: mark / 2) }
            }
        }
        for it in month.marks where it.to == it.from {
            let ball = CGRect(x: left + (CGFloat(place(it.from).column) + 0.5) * cell - mark / 2, y: middle(place(it.from).row) - mark / 2, width: mark, height: mark)
            self.mark { $0.fill(ball, look: .ball(order(it)), plain: Dots.inks(order(it)).low, radius: mark / 2) }
        }
        for day in 1...month.days {
            let isMarked = month.marks.contains { $0.from <= day && day <= $0.to }, at = place(day)
            text("\(day)", x: left + CGFloat(at.column) * cell, width: cell, middle: middle(at.row), font: isMarked ? ShowType.mark : ShowType.small, color: isMarked ? Ink.barText : Ink.barMuted, align: .center)
        }
        let end = first + CGFloat(place(month.days).row + 1) * Bar.showDate
        guard !named.isEmpty else { return y = end }
        let x = isBeside ? left + size + Space.menu : left
        let days = named.map { $0.to > $0.from ? "\($0.from)–\($0.to)" : "\($0.from)" }, width = Self.widest(days) + 1
        y = isBeside ? top + Bar.showLine + Space.unit + Bar.alertRow : end + Space.small
        for (index, it) in named.enumerated() {
            if index > 0 { y += Space.unit }
            text(days[index], x: x, width: width, middle: y + Bar.showLine / 2, color: Dots.inks(index).words, align: .right)
            words(it.label, x: x + width + Space.inset, width: box.maxX - x - width - Space.inset, most: named.count > 5 ? 1 : 2)
        }
        y = max(y, end)
    }

    mutating func add(week: FfiShownBoard.Week) {
        let hours = week.to - week.from, hour = min(large(Bar.showHour), large(Bar.showHours) / CGFloat(hours))
        let every = hours > 12 ? 3 : 2, times = Self.widest(["24:00"], ShowType.small) + Space.small, left = box.minX + times
        // A day with things at the same time is wider, so that their names can be read.
        let shares = week.days.indices.map { day in 0.25 + 0.75 * CGFloat(week.slots.filter { $0.day == day }.map(\.lanes).max() ?? 1) }
        let unit = (box.maxX - left) / shares.reduce(0, +)
        func start(_ day: Int) -> CGFloat { left + shares[..<day].reduce(0, +) * unit }
        for (index, name) in week.days.enumerated() {
            text(name, x: start(index), width: shares[index] * unit, middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted, align: .center)
        }
        let top = y + Bar.alertRow + Space.small
        for at in stride(from: week.from, through: week.to, by: every) {
            let line = top + CGFloat(at - week.from) * hour
            fill(CGRect(x: left, y: line, width: box.maxX - left, height: Space.hairline), Ink.barControl)
            text("\(at):00", x: box.minX, width: times - Space.small, middle: line, font: ShowType.small, color: Ink.barMuted, align: .right)
        }
        let pad = Space.unit, names = week.slots.reduce(into: [String]()) { if !$0.contains($1.label) { $0.append($1.label) } }
        for (index, slot) in week.slots.enumerated() {
            let day = Int(slot.day), width = (shares[day] * unit - Space.unit) / CGFloat(slot.lanes)
            let begin = top + CGFloat(slot.start - week.from * 60) / 60 * hour + Space.hairline
            var height = CGFloat(slot.end - slot.start) / 60 * hour - Space.hairline
            // A short one takes a line for its name when nothing follows it at once.
            let next = week.slots[(index + 1)...].filter { $0.day == slot.day && $0.start >= slot.end }.map(\.start).min() ?? week.to * 60
            height = min(max(height, Bar.alertRow), max(height, CGFloat(next - slot.start) / 60 * hour - Space.hairline))
            let frame = CGRect(x: start(day) + Space.optical + CGFloat(slot.lane) * width, y: begin, width: width - Space.optical, height: height)
            // The same name has the same color on every day.
            let place = names.firstIndex(of: slot.label) ?? 0
            mark { $0.fill(frame, look: .foot(place), plain: Dots.inks(place).deep, radius: min(Radius.badge, height / 2)) }
            let row = TypeSize.small + Space.optical, room = frame.width - 2 * pad
            // A word that is broken twice says less than its beginning.
            let isTight = slot.lanes > 1 && Self.widest(slot.label.components(separatedBy: " "), ShowType.small) > room
            let most = isTight ? 1 : Int((height - Space.optical) / row)
            guard most > 0, room > Space.gap else { continue }
            let lines = ShowType.lines(slot.label, width: room, font: ShowType.small, most: max(1, most))
            let above = lines.count == 1 && height < 2 * row ? (height - row) / 2 : Space.bar
            for (at, line) in lines.enumerated() { text(line, x: frame.minX + pad, width: room, middle: frame.minY + above + (CGFloat(at) + 0.5) * row, font: ShowType.small) }
        }
        y = top + CGFloat(hours) * hour + Space.small
    }

    // MARK: A grid of amounts

    private func heatNames(_ heat: FfiShownBoard.Heat) -> CGFloat {
        let widest = Self.widest(heat.rows.map(\.label), ShowType.small)
        return widest > 0 ? min(widest, box.width * 0.35) + Space.inset : 0
    }

    mutating func add(heat: FfiShownBoard.Heat) {
        let names = heatNames(heat), count = CGFloat(max(1, heat.columns.count)), gap = heat.isByDay ? Space.optical : Space.unit
        let step = min(large(heat.isByDay ? Bar.showCell : Bar.showHabit * 2) + gap, floor((box.width - names + gap) / count))
        let width = max(Space.bar, step - gap), height = heat.isByDay ? width : min(width, large(Bar.showHabit)), left = box.minX + names
        func center(_ index: Int) -> CGFloat { left + CGFloat(index) * step + width / 2 }
        if heat.columns.contains(where: { !$0.isEmpty }) {
            if heat.isByDay {
                // Each month begins at its week.
                var end = left - Space.small
                for (index, name) in heat.columns.enumerated() where !name.isEmpty {
                    let x = left + CGFloat(index) * step, length = ceil(PillView.measure(name, ShowType.small)) + 1
                    guard x >= end + Space.small || end < left, x + length <= box.maxX else { continue }
                    text(name, x: x, width: length, middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted)
                    end = x + length
                }
            } else {
                for it in placed(Array(heat.columns.indices), heat.columns, center) {
                    text(heat.columns[it.index], x: it.x, width: it.width, middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted)
                }
            }
            y += Bar.alertRow + Space.unit
        }
        for (index, row) in heat.rows.enumerated() {
            // Of seven days close to each other every second has its name.
            if !heat.isByDay || index % 2 == 0 && index < 6 || height >= Bar.alertRow {
                text(row.label, x: box.minX, width: names - Space.inset, middle: y + height / 2, font: ShowType.small, color: heat.isByDay ? Ink.barMuted : Ink.barText)
            }
            for (column, cell) in row.cells.enumerated() where cell >= 0 {
                amount(cell, in: CGRect(x: left + CGFloat(column) * step, y: y, width: width, height: height), isPlain: heat.highest.isEmpty)
            }
            y += height + (index < heat.rows.count - 1 ? gap : 0)
        }
        guard !heat.highest.isEmpty else { return }
        // What little and much look like.
        y += Space.small
        let scale = [0, 0.2, 0.45, 0.7, 1], size = Space.inset, last = ceil(PillView.measure(heat.highest, ShowType.small)) + 1
        var x = max(box.minX, min(box.maxX, left + count * step - gap) - last - Space.small - CGFloat(scale.count) * (size + Space.optical) - Space.gap)
        text("0", x: x, width: Space.gap, middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted)
        x += Space.gap
        for cell in scale {
            amount(cell, in: CGRect(x: x, y: y + (Bar.alertRow - size) / 2, width: size, height: size), isPlain: false)
            x += size + Space.optical
        }
        text(heat.highest, x: x + Space.unit, width: last, middle: y + Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted)
        y += Bar.alertRow
    }

    private mutating func amount(_ cell: Double, in frame: CGRect, isPlain: Bool) {
        let radius = min(Space.unit, frame.height / 4)
        guard cell > 0 else { return fill(frame, Ink.barControl, radius: radius) }
        // In 20 steps, so that few pictures are made. What is only yes or no is lit like a mark.
        let look: Dots.Look = isPlain ? .ball(0) : .cell(ceil(min(1, cell) * 20) / 20)
        mark { $0.fill(frame, look: look, plain: isPlain ? Ink.blood : Dots.heat[min(Dots.heat.count - 1, Int(cell * Double(Dots.heat.count) - 0.001))], radius: radius) }
    }
}

private extension FfiShownBoard.Shape {
    var isWords: Bool { if case .text = self { true } else { false } }

    /// It belongs to the title right above it.
    func isTitled(by other: Self) -> Bool { if case .text(let text) = other { text.role == .title } else { false } }

    /// It stands in the middle beside something higher.
    var isCentered: Bool {
        switch self {
        case .rings, .pie, .text, .numbers, .tags: true
        case .group(let group): group.flow == .column && group.parts.count <= 4 && group.parts.contains { $0.shape.isWords }
        default: false
        }
    }
}
