import SwiftUI

/// The voice from frame to frame, and how it was a moment before. Not observed: the canvas asks for it
/// once a frame, and nothing else needs to know.
final class WaveSound {
    /// The time one level of the meter stands for.
    static let step: TimeInterval = 0.05
    private static let tick = step / 3
    /// Sound comes in lumps of a tenth of a second. More than this is behind the voice.
    private static let mostWaiting = 2
    /// How much of the way to a louder and to a quieter level the wave goes in a tick.
    private static let rise: Float = 0.5, fall: Float = 0.14

    /// How loud it was, 0...1, one for every tick, the newest first.
    private(set) var trail: [Float] = []
    private var ticks = 0
    private var nextAt: TimeInterval?
    /// How many levels the sound had when it was last looked at, and when that was.
    private var heard = (count: 0, seconds: 0.0, at: -1.0)
    /// Levels that came at once and count one after the other.
    private var waiting: [Float] = []
    private var level: Float = 0

    /// `newest` are the levels up to now, one for every step of the `seconds` heard.
    func advance(to now: TimeInterval, newest: [Float], seconds: Double) {
        if seconds != heard.seconds {
            let count = Int(seconds / Self.step + 0.01)
            if nextAt != nil { waiting += newest.suffix(max(0, count - heard.count)) }
            heard = (count, seconds, now)
        }
        var next = nextAt ?? now + Self.tick
        // What nobody saw is not caught up with.
        next = max(next, now - Self.step)
        while next <= now {
            if ticks.isMultiple(of: 3) { listen(at: now) }
            let before = trail.first ?? 0
            trail.insert(before + (level - before) * (level > before ? Self.rise : Self.fall), at: 0)
            ticks += 1
            next += Self.tick
        }
        trail.removeLast(max(0, trail.count - WavePicture.memory))
        nextAt = next
    }

    private func listen(at now: TimeInterval) {
        if waiting.count > Self.mostWaiting {
            // The loudest of what is skipped, so that no word goes by unseen.
            let skipped = waiting.count - Self.mostWaiting + 1
            waiting.replaceSubrange(..<skipped, with: [waiting[..<skipped].max() ?? 0])
        }
        if !waiting.isEmpty {
            level = min(1, max(0, waiting.removeFirst()))
        } else if now - heard.at >= 0.25 {
            // A microphone that went quiet mid-word is not still that loud.
            level = 0
        }
    }

    var picture: WavePicture { WavePicture(trail: trail, time: Double(ticks) * Self.tick) }
}

/// The waveform at one moment: all that drawing it takes, because SwiftUI may draw on a thread of
/// its own. The bars stay where they are. The voice lifts the middle first and spreads to both ends, the
/// further the louder it is.
nonisolated struct WavePicture: Equatable, Sendable {
    struct Bar: Equatable {
        var x: CGFloat
        /// How high, 0...1.
        var level: CGFloat
    }

    /// How many ticks the voice takes from the middle to the ends.
    static let memory = 10

    /// How loud it was, the newest first.
    var trail: [Float] = []
    /// Moves each bar a little on its own, while there is a voice.
    var time = 0.0

    func bars(width: CGFloat) -> [Bar] {
        let (step, stroke) = (Tokens.Wave.waveformStep, Tokens.Wave.waveformStrokeMac)
        // One bar in the middle and as many on each side.
        let side = Int((width - stroke) / 2 / step)
        guard width >= stroke else { return [] }
        return (-side...side).map { index in
            Bar(
                x: (width - stroke) / 2 + CGFloat(index) * step,
                level: level(at: Double(abs(index)) / Double(side + 1)) * own(index))
        }
    }

    /// `distance` is 0 in the middle and 1 at the ends.
    private func level(at distance: Double) -> CGFloat {
        let place = distance * Double(Self.memory - 1)
        let (near, far) = (voice(Int(place)), voice(Int(place) + 1))
        let loud = near + (far - near) * (place - place.rounded(.down))
        let reach = 0.3 + 0.8 * loud
        return loud * max(0, 1 - pow(distance / reach, 2))
    }

    private func voice(_ tick: Int) -> Double { trail.indices.contains(tick) ? Double(trail[tick]) : 0 }

    /// No two neighbours are equally high.
    private func own(_ index: Int) -> CGFloat {
        let place = Double(index) * 2.4
        return 0.72 + 0.28 * sin(place + time * (5 + 2 * sin(place * 1.7)))
    }
}

/// Plain upright bars with round ends that swell with the voice. The app and the keyboard draw the
/// same ones. When the microphone closes they settle to dots.
struct WaveformView: View {
    let session: any Dictating
    /// The microphone is open. Without it nothing moves.
    let isRunning: Bool

    @Environment(\.accessibilityReduceMotion) private var reducesMotion
    @State private var sound = WaveSound()

    var body: some View {
        TimelineView(.animation(minimumInterval: reducesMotion ? 0.1 : nil, paused: !isRunning)) { time in
            // Read here and nowhere earlier: whoever reads a level is drawn again with each of them.
            WaveBars(
                picture: reducesMotion ? still : moving(at: time.date.timeIntervalSinceReferenceDate),
                strength: isRunning ? 1 : 0)
        }
        .animation(Moves.change(reducesMotion), value: isRunning)
        .accessibilityHidden(true)
    }

    private func moving(at now: TimeInterval) -> WavePicture {
        if isRunning { sound.advance(to: now, newest: session.levels, seconds: session.seconds) }
        return sound.picture
    }

    /// All bars at once, ten times a second.
    private var still: WavePicture {
        WavePicture(trail: Array(repeating: session.levels.last ?? 0, count: WavePicture.memory))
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
            let most = max(least, size.height)
            for bar in picture.bars(width: size.width) {
                let height = least + (most - least) * bar.level * strength
                let shape = Path(
                    roundedRect: CGRect(x: bar.x, y: (size.height - height) / 2, width: width, height: height),
                    cornerRadius: width / 2)
                context.opacity = 1 - strength
                context.fill(shape, with: .color(muted))
                context.opacity = strength
                context.fill(shape, with: .color(text))
            }
        }
    }
}
