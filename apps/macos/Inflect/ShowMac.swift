import AppKit
import InflectCore

/// How the Mac is: one bar below its title, or a row for each with its symbol, name, bar and value.
struct MacParts: ShownParts {
    private typealias Bar = DesignTokens.Bar
    private let gauges: [FfiShownMac.Gauge]
    private let box: CGRect
    let bottom: CGFloat
    let spots: [ShowLayout.Spot] = []
    let spoken: String
    private let isAlone: Bool

    init(_ mac: FfiShownMac, box: CGRect) {
        (gauges, self.box) = (mac.gauges, box)
        isAlone = mac.gauges.count == 1 && mac.gauges[0].name.isEmpty
        bottom = box.minY + (isAlone ? Bar.showBar : CGFloat(mac.gauges.count) * Bar.showLine)
        spoken = mac.gauges.map(\.label).joined(separator: ". ")
    }

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        func bar(_ part: Double, x: CGFloat, width: CGFloat, middle: CGFloat) {
            let frame = CGRect(x: x, y: middle - Bar.showBar / 2, width: width, height: Bar.showBar)
            canvas.fill(frame, Ink.bloodDeep, radius: Bar.showBar / 2)
            guard part > 0 else { return }
            // Never narrower than it is high, or its ends would not be round.
            canvas.fill(CGRect(x: x, y: frame.minY, width: max(Bar.showBar, width * min(1, part)), height: Bar.showBar), Ink.blood, radius: Bar.showBar / 2)
        }
        if isAlone { return bar(gauges[0].part, x: box.minX, width: box.width, middle: box.minY + Bar.showBar / 2) }
        func widest(_ words: [String]) -> CGFloat { words.map { ceil(PillView.measure($0, ShowType.line)) }.max() ?? 0 }
        let mark = Bar.buddyRowSource, names = widest(gauges.map(\.name)), values = widest(gauges.map(\.value))
        let start = box.minX + mark + Space.small + names + Space.gap, end = box.maxX - values - Space.gap
        for (index, gauge) in gauges.enumerated() {
            let middle = box.minY + (CGFloat(index) + 0.5) * Bar.showLine
            canvas.symbol(gauge.symbol, at: CGPoint(x: box.minX + mark / 2, y: middle), fit: mark, color: Ink.barMuted)
            canvas.text(gauge.name, x: box.minX + mark + Space.small, width: names, middle: middle)
            bar(gauge.part, x: start, width: max(0, end - start), middle: middle)
            canvas.text(gauge.value, x: box.maxX - values, width: values, middle: middle, color: Ink.barMuted, align: .right)
        }
    }
}

extension FfiShownMac {
    /// In the header.
    var symbol: String { gauges.count == 1 ? gauges[0].symbol : "desktopcomputer" }
}

extension FfiShownMac.Gauge {
    var symbol: String {
        switch of {
        case .battery: "battery.75"
        case .storage: "internaldrive.fill"
        case .volume: part > 0 ? "speaker.wave.2.fill" : "speaker.slash.fill"
        }
    }
}
