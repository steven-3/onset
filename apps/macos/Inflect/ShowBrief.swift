import AppKit
import InflectCore

/// The brief of the day: the weather in two lines, and below it the day like any other.
struct BriefParts: ShownParts {
    private typealias Bar = DesignTokens.Bar
    private let weather: FfiShownNow?
    private let day: AgendaParts
    private let sky: CGRect
    private let credit: CGRect
    let bottom: CGFloat
    let spots: [ShowLayout.Spot]
    let spoken: String

    init(_ brief: FfiShownBrief, box: CGRect) {
        weather = brief.weather
        sky = CGRect(x: box.minX, y: box.minY, width: box.width, height: weather == nil ? 0 : Bar.showLine + Bar.alertRow)
        let width = ceil(PillView.measure(weather?.credit ?? "", ShowType.small))
        let credit = CGRect(x: box.maxX - width, y: sky.minY + Bar.showLine, width: width, height: Bar.alertRow)
        self.credit = credit
        day = AgendaParts(brief.agenda, box: CGRect(x: box.minX, y: weather == nil ? box.minY : sky.maxY + Space.small, width: box.width, height: 0))
        bottom = brief.agenda.days.isEmpty ? sky.maxY : day.bottom
        spots = (weather.map { [ShowLayout.Spot(frame: credit.insetBy(dx: -Space.tight, dy: 0), action: .source($0.creditUrl), name: $0.credit)] } ?? []) + day.spots
        spoken = [weather.map { "\($0.place), \($0.temperature). \($0.words)" } ?? "", day.spoken].filter { !$0.isEmpty }.joined(separator: ". ")
    }

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        if let weather {
            let middle = sky.minY + Bar.showLine / 2, words = sky.minX + Bar.buddyRowSource + Space.gap
            canvas.symbol(weather.sky.symbol(day: weather.isDay), at: CGPoint(x: sky.minX + Bar.buddyRowSource / 2, y: middle), fit: Bar.buddyRowSource, color: Ink.barText)
            let degrees = ceil(PillView.measure(weather.temperature, ShowType.strong))
            canvas.text(weather.temperature, x: words, width: degrees + 1, middle: middle, font: ShowType.strong)
            let rest = words + degrees + Space.small
            canvas.text(weather.words, x: rest, width: sky.maxX - rest, middle: middle)
            canvas.text(weather.place, x: words, width: credit.minX - Space.gap - words, middle: credit.midY, font: ShowType.small, color: Ink.barMuted)
            canvas.text(weather.credit, x: credit.minX, width: credit.width + 1, middle: credit.midY, font: ShowType.small,
                        color: lit == .source(weather.creditUrl) ? Ink.barText : Ink.barMuted)
        }
        day.draw(canvas, lit: lit)
    }
}
