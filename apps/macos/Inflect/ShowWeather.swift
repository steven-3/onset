import AppKit
import InflectCore

/// The sky and the temperature at the left, the next hours beside them as a hill of red dots, and the days below, each with
/// a bar from its lowest to its highest temperature.
struct WeatherParts: ShownParts {
    private typealias Bar = DesignTokens.Bar
    private let weather: FfiShownWeather
    private let box: CGRect
    private let left: CGFloat
    private let hill: CGRect
    /// Below the hill: the sky of each hour, the chance of rain where there is any, and the hours.
    private let skies: CGFloat
    private let rains: CGFloat
    private let hours: CGFloat
    private let days: CGFloat
    private let credit: CGRect
    let bottom: CGFloat
    let spots: [ShowLayout.Spot]
    let spoken: String

    /// `left` is where the words of the card begin.
    init(_ weather: FfiShownWeather, box: CGRect, left: CGFloat) {
        (self.weather, self.box, self.left) = (weather, box, left)
        // The temperatures stand above the hill.
        hill = CGRect(x: left, y: box.minY + Bar.showLine, width: box.maxX - left, height: weather.hours.isEmpty ? 0 : Bar.showHill)
        skies = hill.maxY + Bar.showLine / 2 + Space.optical
        rains = skies + Bar.alertRow
        hours = weather.hours.contains { !$0.rain.isEmpty } ? rains + Bar.alertRow : rains
        days = weather.hours.isEmpty ? box.minY : hours + Bar.showLine / 2 + Space.gap
        let end = days + CGFloat(weather.days.count) * Bar.showLine + Space.small
        let width = ceil(PillView.measure(weather.credit, ShowType.small))
        credit = CGRect(x: box.maxX - width, y: end, width: width, height: AlertLayout.row)
        bottom = credit.maxY
        spots = [ShowLayout.Spot(frame: credit.insetBy(dx: -Space.tight, dy: 0), action: .source(weather.creditUrl), name: weather.credit)]
        spoken = (weather.hours.map(\.label) + weather.days.map(\.label)).joined(separator: ". ")
    }

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        if !weather.hours.isEmpty { drawHours(canvas) }
        for (index, day) in weather.days.enumerated() {
            draw(day, first: index == 0, middle: days + (CGFloat(index) + 0.5) * Bar.showLine, canvas)
        }
        canvas.text(weather.credit, x: credit.minX, width: credit.width + 1, middle: credit.midY, font: ShowType.small,
                    color: lit == .source(weather.creditUrl) ? Ink.barText : Ink.barMuted)
    }

    private func drawHours(_ canvas: ShowLayout.Canvas) {
        let hours = weather.hours, column = hill.width / CGFloat(hours.count)
        // The sky stands under Buddy, in his column.
        let center = box.minX + Bar.buddySymbol / 2
        canvas.symbol(weather.sky.symbol(day: weather.isDay), at: CGPoint(x: center, y: hill.minY + Space.small), fit: Bar.showSky, color: Ink.barText)
        canvas.text(weather.temperature, x: box.minX, width: Bar.buddySymbol, middle: hill.maxY + Space.unit, font: ShowType.large, align: .center)
        if let image = Hill.image(hours.map(\.height), width: hill.width, height: hill.height) { canvas.dots(image, in: hill) }
        // In a language with long hours only every other one fits.
        let widest = hours.map { PillView.measure($0.when, ShowType.small) }.max() ?? 0
        let step = widest + Space.tight > column ? 2 : 1
        for (index, hour) in hours.enumerated() {
            let x = hill.minX + CGFloat(index) * column
            let top = hill.minY + (1 - Hill.share(hour.height)) * hill.height
            canvas.text(hour.temperature, x: x, width: column, middle: top - Bar.showLine / 2, font: ShowType.small, align: .center)
            canvas.symbol(hour.sky.symbol(day: hour.isDay), at: CGPoint(x: x + column / 2, y: skies), fit: Bar.buddyRowSource, color: Ink.barText)
            canvas.text(hour.rain, x: x, width: column, middle: rains, font: ShowType.small, color: Ink.buddySchedule, align: .center)
            guard index % step == 0 else { continue }
            let room = column * CGFloat(step)
            canvas.text(hour.when, x: x + column / 2 - room / 2, width: room, middle: self.hours, font: ShowType.small, color: Ink.barMuted, align: .center)
        }
    }

    private func draw(_ day: FfiShownWeatherDay, first: Bool, middle: CGFloat, _ canvas: ShowLayout.Canvas) {
        // Today is meant when no day was asked about. Then the others are to be read as well.
        let any = weather.days.contains(where: \.isMeant), strong = day.isMeant || !any
        canvas.text(day.name, x: box.minX, width: left - box.minX, middle: middle, font: day.isMeant ? ShowType.strong : ShowType.line, color: strong ? Ink.barText : Ink.barMuted)
        canvas.symbol(day.sky.symbol(day: true), at: CGPoint(x: left + Bar.buddyRowSource / 2, y: middle), fit: Bar.buddyRowSource, color: strong ? Ink.barText : Ink.barMuted)
        let word = Bar.showDegrees
        canvas.text(day.rain, x: left + Space.menu, width: word, middle: middle, font: ShowType.small, color: Ink.buddySchedule, align: .right)
        let low = left + Space.menu + word + Space.small
        canvas.text(day.low, x: low, width: word, middle: middle, color: Ink.barMuted, align: .right)
        canvas.text(day.high, x: box.maxX - word, width: word, middle: middle, color: strong ? Ink.barText : Ink.barMuted, align: .right)
        let track = CGRect(x: low + word + Space.gap, y: middle - Bar.showBar / 2, width: box.maxX - low - 2 * word - Space.gap - Space.small, height: Bar.showBar)
        canvas.fill(track, Ink.barControl, radius: Bar.showBar / 2)
        let from = track.minX + CGFloat(day.from) * (track.width - Bar.showBar)
        let to = track.minX + CGFloat(day.to) * (track.width - Bar.showBar) + Bar.showBar
        canvas.fill(CGRect(x: from, y: track.minY, width: to - from, height: track.height), day.isMeant || (first && !any) ? Ink.blood : Ink.bloodDeep, radius: Bar.showBar / 2)
    }
}

extension FfiSky {
    func symbol(day: Bool) -> String {
        switch self {
        case .clear: day ? "sun.max.fill" : "moon.stars.fill"
        case .partlyCloudy: day ? "cloud.sun.fill" : "cloud.moon.fill"
        case .cloudy: "cloud.fill"
        case .fog: "cloud.fog.fill"
        case .rain: "cloud.rain.fill"
        case .snow: "cloud.snow.fill"
        case .thunder: "cloud.bolt.rain.fill"
        }
    }
}

/// The dots under the temperatures and other amounts over time. They are brightest along the upper edge, the hotter the
/// higher it is, and thin out below it.
@MainActor enum Hill {
    private struct Key: Equatable { let heights: [Double], width: CGFloat, height: CGFloat }
    /// A card is drawn many times and shows one.
    private static var made: (key: Key, image: CGImage)?

    /// The lowest temperature still stands on some of it.
    static func share(_ height: Double) -> CGFloat { 0.35 + 0.65 * CGFloat(height) }

    static func image(_ heights: [Double], width: CGFloat, height: CGFloat) -> CGImage? {
        guard !NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast else { return nil }
        let key = Key(heights: heights, width: width, height: height)
        if let made, made.key == key { return made.image }
        let columns = Int(width / Dither.cell), rows = Int(height / Dither.cell)
        let edge = (0..<columns).map { column -> Double in
            // From the middle of one hour to that of the next, without corners.
            let at = (Double(column) + 0.5) / Double(columns) * Double(heights.count) - 0.5
            let first = min(max(Int(floor(at)), 0), heights.count - 1), next = min(first + 1, heights.count - 1)
            let part = min(max(at - Double(first), 0), 1), smooth = part * part * (3 - 2 * part)
            return Double(share(heights[first] * (1 - smooth) + heights[next] * smooth))
        }
        let image = Dither.image(columns: columns, rows: rows, inks: Dots.heat.map(\.cgColor)) { column, row in
            let up = 1 - (Double(row) + 0.5) / Double(rows), top = edge[column]
            guard up <= top else { return 0 }
            let side = min(Double(column), Double(columns - 1 - column)) / 12
            return (0.25 + 0.6 * top) * pow(up / top, 1.8) * min(1, 0.3 + side)
        }
        if let image { made = (key, image) }
        return image
    }
}
