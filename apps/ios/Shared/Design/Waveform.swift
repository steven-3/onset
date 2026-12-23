import SwiftUI

/// The bars of the waveform, one for every 50 ms of real sound. Not observed: the canvas asks for
/// it once a frame, and nothing else needs to know.
final class WaveformTrack {
    static let step: TimeInterval = 0.05

    private(set) var levels: [Float] = []
    /// How far the newest bar has grown, 0...1.
    private(set) var growth: CGFloat = 1
    private var nextAt: TimeInterval?
    /// How many levels the sound had when it was last looked at, and when that was.
    private var heard = (count: 0, seconds: 0.0, at: -1.0)
    /// Levels that came at once and get a bar each, one after the other.
    private var waiting: [Float] = []
    private let limit = 200
    /// Sound comes in lumps of a tenth of a second. More than this is behind the voice.
    private static let mostWaiting = 3

    /// Starts with the sound of a dictation that was running before this view.
    func begin(with earlier: [Float]) {
        if nextAt == nil { levels = earlier }
    }

    /// `newest` are the levels up to now, one for every 50 ms of the `seconds` heard.
    func advance(to now: TimeInterval, newest: [Float], seconds: Double) {
        if seconds != heard.seconds {
            let count = Int(seconds / Self.step + 0.01)
            if nextAt != nil { waiting += newest.suffix(max(0, count - heard.count)) }
            heard = (count, seconds, now)
        }
        var next = nextAt ?? now + Self.step
        // After a pause of the process there is nothing to catch up with.
        if now - next > 1 { next = now }
        while next <= now {
            if waiting.count > Self.mostWaiting {
                // The loudest of what is skipped, so that no word goes by without a bar.
                let skipped = waiting.count - Self.mostWaiting + 1
                waiting.replaceSubrange(..<skipped, with: [waiting[..<skipped].max() ?? 0])
            }
            // A microphone that went quiet mid-word is not still that loud.
            let last = now - heard.at < 0.25 ? levels.last ?? 0 : 0
            levels.append(waiting.isEmpty ? last : waiting.removeFirst())
            next += Self.step
        }
        if levels.count > limit { levels.removeFirst(levels.count - limit) }
        nextAt = next
        growth = 1 - CGFloat((next - now) / Self.step)
    }

    var picture: WavePicture { WavePicture(levels: levels, growth: growth) }
}

/// The waveform at one moment: all that drawing it takes, because SwiftUI may draw on a thread of
/// its own.
nonisolated struct WavePicture: Equatable, Sendable {
    struct Bar: Equatable {
        var x: CGFloat
        /// How loud, 0...1.
        var level: CGFloat
        var opacity: Double
    }

    var levels: [Float]
    /// How far the newest bar has grown, 0...1. Nothing: the bars stay where they are, in the middle.
    var growth: CGFloat?

    func bars(width: CGFloat) -> [Bar] {
        growth.map { moving(in: width, growth: $0) } ?? still(in: width)
    }

    /// The whole width from the start, silent where nothing was said yet. The newest bar grows at
    /// the right end while the oldest leaves at the left.
    private func moving(in width: CGFloat, growth: CGFloat) -> [Bar] {
        let slots = Int((width - Tokens.Wave.waveformStrokeMac) / Tokens.Wave.waveformStep)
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

    private func still(in width: CGFloat) -> [Bar] {
        let start = max(0, (width - CGFloat(levels.count) * Tokens.Wave.waveformStep) / 2)
        return levels.enumerated().map { index, level in
            Bar(x: start + CGFloat(index) * Tokens.Wave.waveformStep, level: CGFloat(min(1, max(0, level))), opacity: 1)
        }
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
            // Read here and nowhere earlier: whoever reads a level is drawn again with each of them.
            WaveBars(
                picture: staysInPlace ? still : moving(at: time.date.timeIntervalSinceReferenceDate),
                strength: isRunning ? 1 : 0)
        }
        .animation(Moves.change(reducesMotion), value: isRunning)
        // Sound goes from left to right in every language.
        .environment(\.layoutDirection, .leftToRight)
        .accessibilityHidden(true)
    }

    private func moving(at now: TimeInterval) -> WavePicture {
        track.begin(with: session.levels)
        if isRunning { track.advance(to: now, newest: session.levels, seconds: session.seconds) }
        return track.picture
    }

    private var still: WavePicture {
        let count = isMeter ? Self.meterCount : Self.reducedCount
        let levels = session.levels.suffix(count)
        return WavePicture(levels: Array(repeating: 0, count: count - levels.count) + levels)
    }
}

/// The bars at one moment. `strength` goes to 0 when they settle.
struct WaveBars: View, Animatable {
    let picture: WavePicture
    var strength: Double

    nonisolated var animatableData: Double {
        get { strength }
        set { strength = newValue }
    }

    var body: some View {
        // Values only. In a closure that belongs to the main actor, Swift ends the process when SwiftUI
        // draws on another thread.
        Canvas { @Sendable [picture, strength, muted = Palette.barMuted, text = Palette.barText] context, size in
            let (width, least) = (Tokens.Wave.waveformStrokeMac, Tokens.Wave.waveformMin)
            let most = min(size.height, Tokens.Wave.waveformMax)
            context.translateBy(x: Tokens.Wave.waveformStep, y: 0)
            for bar in picture.bars(width: size.width - Tokens.Wave.waveformStep) {
                let height = least + (most - least) * bar.level * strength
                let shape = Path(
                    roundedRect: CGRect(x: bar.x, y: (size.height - height) / 2, width: width, height: height),
                    cornerRadius: width / 2)
                context.opacity = bar.opacity * (1 - strength)
                context.fill(shape, with: .color(muted))
                context.opacity = bar.opacity * strength
                context.fill(shape, with: .color(text))
            }
        }
        // Room for the bar that leaves, which would be cut in half.
        .padding(.leading, -Tokens.Wave.waveformStep)
    }
}
