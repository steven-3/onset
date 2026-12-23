import SwiftUI

/// The bars of the waveform, one for every 50 ms of real sound. Not observed: the canvas asks for
/// it once a frame, and nothing else needs to know.
final class WaveformTrack {
    static let step: TimeInterval = 0.05

    private(set) var levels = MarkShape.firstLevels
    /// How far the newest bar has grown, 0...1.
    private(set) var growth: CGFloat = 1
    private var nextAt: TimeInterval?
    private var heard = (seconds: -1.0, at: 0.0)
    private let limit = 200

    /// Starts with the sound of a dictation that was running before this view.
    func begin(with earlier: [Float]) {
        if nextAt == nil { levels += earlier }
    }

    func advance(to now: TimeInterval, level: Float, seconds: Double) {
        if seconds != heard.seconds { heard = (seconds, now) }
        var next = nextAt ?? now + Self.step
        // After a pause of the process there is nothing to catch up with.
        if now - next > 1 { next = now }
        while next <= now {
            // A microphone that went quiet mid-word is not still that loud.
            levels.append(now - heard.at < 0.25 ? level : 0)
            next += Self.step
        }
        if levels.count > limit { levels.removeFirst(levels.count - limit) }
        nextAt = next
        growth = 1 - CGFloat((next - now) / Self.step)
    }

    struct Bar: Equatable {
        var x: CGFloat
        var height: CGFloat
        var opacity: Double
    }

    /// Bars fill the room from the left, then move on with the newest at the right end, and the
    /// oldest fade out.
    func bars(width: CGFloat, height: CGFloat) -> [Bar] {
        // One place stays free at the right end, for the bar that is coming.
        let slots = Int((width - MarkShape.bar) / MarkShape.pitch)
        guard slots > 0 else { return [] }
        let isMoving = levels.count > slots
        let shown = levels.suffix(slots + 1)
        return shown.enumerated().map { index, level in
            let x = isMoving
                ? (CGFloat(slots + index - shown.count) + 1 - growth) * MarkShape.pitch : CGFloat(index) * MarkShape.pitch
            let isNewest = index == shown.count - 1 && levels.count > MarkShape.firstLevels.count
            return Bar(
                x: x, height: Self.height(level, of: height, growth: isNewest ? growth : 1),
                opacity: isMoving ? min(1, max(0, Double((x + MarkShape.bar) / 48))) : 1)
        }
    }

    static func height(_ level: Float, of height: CGFloat, growth: CGFloat = 1) -> CGFloat {
        MarkShape.bar + (height - MarkShape.bar) * CGFloat(min(1, max(0, level))) * growth
    }
}

struct WaveformView: View {
    enum Style: Equatable {
        case moving
        /// A few bars that change where they are, ten times a second.
        case still(count: Int)
    }

    let session: any Dictating
    var style = Style.moving
    /// The microphone is open. Without it nothing is drawn over time.
    let isRunning: Bool
    @State private var track = WaveformTrack()

    var body: some View {
        TimelineView(.animation(minimumInterval: style == .moving ? nil : 0.1, paused: !isRunning)) { time in
            Canvas(rendersAsynchronously: false) { context, size in
                let color = GraphicsContext.Shading.foreground
                for bar in bars(in: size, at: time.date.timeIntervalSinceReferenceDate) {
                    context.opacity = bar.opacity
                    context.fill(
                        Path(roundedRect: CGRect(
                            x: bar.x, y: (size.height - bar.height) / 2,
                            width: MarkShape.bar, height: bar.height), cornerRadius: MarkShape.bar / 2),
                        with: color)
                }
            }
        }
        // Sound goes from left to right in every language.
        .environment(\.layoutDirection, .leftToRight)
        .accessibilityHidden(true)
    }

    private func bars(in size: CGSize, at now: TimeInterval) -> [WaveformTrack.Bar] {
        switch style {
        case .moving:
            // Read here and nowhere earlier: whoever reads a level is drawn again with each of them.
            track.begin(with: session.levels)
            if isRunning { track.advance(to: now, level: session.levels.last ?? 0, seconds: session.seconds) }
            return track.bars(width: size.width, height: size.height)
        case .still(let count):
            let levels = session.levels.suffix(count)
            return (0..<count).map { index in
                let position = index - (count - levels.count)
                let level = position >= 0 ? levels[levels.startIndex + position] : 0
                return .init(
                    x: CGFloat(index) * MarkShape.pitch,
                    height: WaveformTrack.height(level, of: size.height), opacity: 1)
            }
        }
    }
}
