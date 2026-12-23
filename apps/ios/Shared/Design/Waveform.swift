import SwiftUI

/// The bars of the waveform, one for every 50 ms of real sound. Not observed: the canvas asks for
/// it once a frame, and nothing else needs to know.
final class WaveformTrack {
    static let step: TimeInterval = 0.05

    private(set) var levels: [Float] = []
    /// How far the newest bar has grown, 0...1.
    private(set) var growth: CGFloat = 1
    private var nextAt: TimeInterval?
    private var heard = (seconds: -1.0, at: 0.0)
    private let limit = 200

    /// Starts with the sound of a dictation that was running before this view.
    func begin(with earlier: [Float]) {
        if nextAt == nil { levels = earlier }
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
        /// How loud, 0...1.
        var level: CGFloat
        var opacity: Double
    }

    /// The whole width from the start, silent where nothing was said yet. The newest bar grows at
    /// the right end while the oldest leaves at the left.
    func bars(width: CGFloat) -> [Bar] {
        let slots = Self.slots(in: width)
        guard slots > 0 else { return [] }
        let recent = levels.suffix(slots + 1)
        let shown = Array(repeating: 0, count: slots + 1 - recent.count) + recent
        return shown.enumerated().map { index, level in
            let isNewest = index == slots
            return Bar(
                x: (CGFloat(index) - growth) * Tokens.Wave.waveformStep,
                level: CGFloat(min(1, max(0, level))) * (isNewest ? growth : 1),
                opacity: isNewest ? growth : index == 0 ? 1 - growth : 1)
        }
    }

    private static func slots(in width: CGFloat) -> Int {
        Int((width - Tokens.Wave.waveformStrokeMac) / Tokens.Wave.waveformStep)
    }
}

/// Plain upright bars with round ends that move with the voice. The app and the keyboard draw the
/// same ones. When the microphone closes they settle to dots.
struct WaveformView: View {
    let session: any Dictating
    /// The microphone is open. Without it nothing moves.
    let isRunning: Bool
    /// A few bars that change where they are, ten times a second. Always so with Reduce Motion.
    var isMeter = false

    @Environment(\.accessibilityReduceMotion) private var reducesMotion
    @State private var track = WaveformTrack()

    private static let meterCount = 7
    private static let reducedCount = 12
    static let meterWidth = CGFloat(meterCount) * Tokens.Wave.waveformStep

    var body: some View {
        let staysInPlace = isMeter || reducesMotion
        TimelineView(.animation(minimumInterval: staysInPlace ? 0.1 : nil, paused: !isRunning)) { time in
            GeometryReader { space in
                WaveBars(
                    bars: staysInPlace
                        ? still(in: space.size.width) : moving(in: space.size.width, at: time.date.timeIntervalSinceReferenceDate),
                    strength: isRunning ? 1 : 0)
            }
        }
        .animation(Moves.change(reducesMotion), value: isRunning)
        // Sound goes from left to right in every language.
        .environment(\.layoutDirection, .leftToRight)
        .accessibilityHidden(true)
    }

    private func moving(in width: CGFloat, at now: TimeInterval) -> [WaveformTrack.Bar] {
        // Read here and nowhere earlier: whoever reads a level is drawn again with each of them.
        track.begin(with: session.levels)
        if isRunning { track.advance(to: now, level: session.levels.last ?? 0, seconds: session.seconds) }
        return track.bars(width: width)
    }

    private func still(in width: CGFloat) -> [WaveformTrack.Bar] {
        let count = isMeter ? Self.meterCount : Self.reducedCount
        let levels = session.levels.suffix(count)
        let start = max(0, (width - CGFloat(count) * Tokens.Wave.waveformStep) / 2)
        return (0..<count).map { index in
            let position = index - (count - levels.count)
            return .init(
                x: start + CGFloat(index) * Tokens.Wave.waveformStep,
                level: position >= 0 ? CGFloat(min(1, max(0, levels[levels.startIndex + position]))) : 0, opacity: 1)
        }
    }
}

/// The bars at one moment. `strength` goes to 0 when they settle.
private struct WaveBars: View, Animatable {
    let bars: [WaveformTrack.Bar]
    var strength: Double

    var animatableData: Double {
        get { strength }
        set { strength = newValue }
    }

    var body: some View {
        Canvas { context, size in
            let (width, least) = (Tokens.Wave.waveformStrokeMac, Tokens.Wave.waveformMin)
            let most = min(size.height, Tokens.Wave.waveformMax)
            context.translateBy(x: Tokens.Wave.waveformStep, y: 0)
            for bar in bars {
                let height = least + (most - least) * bar.level * strength
                let shape = Path(
                    roundedRect: CGRect(x: bar.x, y: (size.height - height) / 2, width: width, height: height),
                    cornerRadius: width / 2)
                context.opacity = bar.opacity * (1 - strength)
                context.fill(shape, with: .color(Palette.barMuted))
                context.opacity = bar.opacity * strength
                context.fill(shape, with: .color(Palette.barText))
            }
        }
        // Room for the bar that leaves, which would be cut in half.
        .padding(.leading, -Tokens.Wave.waveformStep)
    }
}
