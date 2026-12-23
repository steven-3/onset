import CoreHaptics
import UIKit

/// The taps of the keys, made with Core Haptics as Apple’s keyboard makes its own.
///
/// The Taptic Engine takes some 50 ms to wake up. So each key keeps it awake for the next one, and
/// two seconds after the last key it rests, as with Apple’s keyboard.
final class KeyTaps {
    private static let staysAwake: TimeInterval = 2
    /// A tap that comes later than this belongs to no key any more.
    private static let patience: TimeInterval = 0.12

    private var engine: CHHapticEngine?
    private var isRunning = false
    private var isStarting = false
    private var players: [String: any CHHapticPatternPlayer] = [:]
    private var idle: Timer?
    /// The key that woke the engine.
    private var waiting: (tap: KeyFeel.Tap, since: Date)?

    func play(_ tap: KeyFeel.Tap) {
        if !isRunning || !start(tap) { waiting = (tap, .now) }
        wake()
    }

    func wake() {
        idle?.invalidate()
        idle = Timer.scheduledTimer(withTimeInterval: Self.staysAwake, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.rest() }
        }
        guard !isRunning, !isStarting, CHHapticEngine.capabilitiesForHardware().supportsHaptics else { return }
        if engine == nil { engine = make() }
        guard let engine else { return }
        isStarting = true
        engine.start { @Sendable [weak self] error in
            Task { @MainActor in self?.started(error == nil) }
        }
    }

    /// The keyboard went away, or nobody types.
    func rest() {
        idle?.invalidate()
        idle = nil
        isRunning = false
        engine?.stop()
    }

    private func started(_ succeeded: Bool) {
        isStarting = false
        isRunning = succeeded
        defer { waiting = nil }
        guard succeeded else { return drop() }
        if let waiting, waiting.since.timeIntervalSinceNow > -Self.patience { _ = start(waiting.tap) }
    }

    private func start(_ tap: KeyFeel.Tap) -> Bool {
        guard let engine else { return false }
        do {
            let name = "\(tap.strength) \(tap.sharpness)"
            let player = try players[name] ?? engine.makePlayer(with: CHHapticPattern(events: [
                CHHapticEvent(eventType: .hapticTransient, parameters: [
                    CHHapticEventParameter(parameterID: .hapticIntensity, value: tap.strength),
                    CHHapticEventParameter(parameterID: .hapticSharpness, value: tap.sharpness),
                ], relativeTime: 0),
            ], parameters: []))
            players[name] = player
            try player.start(atTime: CHHapticTimeImmediate)
            return true
        } catch {
            drop()
            return false
        }
    }

    private func make() -> CHHapticEngine? {
        guard let engine = try? CHHapticEngine() else { return nil }
        // Without sound it leaves the microphone and other apps’ music alone.
        engine.playsHapticsOnly = true
        // iOS stops it for a call or when the keyboard sleeps, and starts its service over at times.
        engine.stoppedHandler = { @Sendable [weak self] _ in Task { @MainActor in self?.isRunning = false } }
        engine.resetHandler = { @Sendable [weak self] in Task { @MainActor in self?.drop() } }
        return engine
    }

    private func drop() {
        (engine, isRunning, isStarting) = (nil, false, false)
        players = [:]
    }
}
