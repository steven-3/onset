import AudioToolbox
import CoreHaptics
import UIKit

/// What the hand feels and the ear hears. iOS plays no haptic without Full Access.
///
/// The Taptic Engine takes some 50 ms to wake up. So each key keeps it awake for the next one, and
/// two seconds after the last key it rests, as with Apple’s keyboard.
final class KeyboardFeel {
    /// iOS lets go of a prepared generator after about this long, and Apple’s keyboard of its engine.
    static let staysAwake: TimeInterval = 2

    private unowned let view: UIView
    private lazy var medium = UIImpactFeedbackGenerator(style: .medium, view: view)
    private lazy var light = UIImpactFeedbackGenerator(style: .light, view: view)
    private lazy var rigid = UIImpactFeedbackGenerator(style: .rigid, view: view)
    private lazy var soft = UIImpactFeedbackGenerator(style: .soft, view: view)
    private lazy var selection = UISelectionFeedbackGenerator(view: view)
    private lazy var notice = UINotificationFeedbackGenerator(view: view)
    private lazy var detailed = DetailedTaps()

    /// Nil: the keys give no haptic.
    var keys: KeyFeel?
    /// iOS plays the clicks for delete and space only with Full Access.
    var hasFullAccess = false
    var playsClicks = true

    init(_ view: UIView) { self.view = view }

    /// The keyboard is there: the first key should not wait for the engine.
    func wake() {
        switch keys {
        case .light: light.prepare()
        case .crisp: rigid.prepare()
        case .detailed: detailed.wake()
        case nil: break
        }
    }

    /// The keyboard went away.
    func rest() { if keys == .detailed { detailed.rest() } }

    func play(_ press: KeyPress) {
        if let keys {
            let tap = keys.tap(for: press)
            switch keys {
            case .light: light.impactOccurred(intensity: tap.strength)
            case .crisp: rigid.impactOccurred(intensity: tap.strength)
            case .detailed: if !detailed.play(tap) { light.impactOccurred(intensity: 1) }
            }
            wake()
        }
        if playsClicks, let click = press.click { play(click) }
    }

    /// `playInputClick` has the one sound of a letter and follows "Keyboard Clicks" in the iPhone’s
    /// settings. The other two sounds have no such call. They are silent when the phone is.
    private func play(_ click: KeyPress.Click) {
        switch click {
        case .delete where hasFullAccess: Self.sound(1155)
        case .modifier where hasFullAccess: Self.sound(1156)
        default: UIDevice.current.playInputClick()
        }
    }

    private static let sounds = DispatchQueue(label: "app.onset.key-clicks", qos: .userInteractive)
    /// Off the main thread: the sound service may keep its caller waiting.
    private static func sound(_ id: SystemSoundID) { sounds.async { AudioServicesPlaySystemSound(id) } }

    func play(_ feel: BarFeel) {
        switch feel {
        case .listening: medium.impactOccurred(intensity: 0.8)
        case .stopped: light.impactOccurred()
        case .inserted: notice.notificationOccurred(.success)
        case .cancelled: soft.impactOccurred(intensity: 0.5)
        case .atCancelPoint: selection.selectionChanged()
        case .warning: notice.notificationOccurred(.warning)
        case .resized: soft.impactOccurred(intensity: 0.4)
        }
    }
}

/// Taps made with Core Haptics, which has sharpness beside strength. Goes with `KeyFeel.detailed`.
private final class DetailedTaps {
    private var engine: CHHapticEngine?
    private var isRunning = false
    private var isStarting = false
    private var players: [String: any CHHapticPatternPlayer] = [:]
    private var idle: Timer?

    /// False when this phone or this moment allows none.
    func play(_ tap: KeyFeel.Tap) -> Bool {
        guard isRunning, let engine else { return false }
        do {
            let name = "\(tap.strength) \(tap.sharpness)"
            let player = try players[name] ?? engine.makePlayer(with: CHHapticPattern(events: [
                CHHapticEvent(eventType: .hapticTransient, parameters: [
                    CHHapticEventParameter(parameterID: .hapticIntensity, value: Float(tap.strength)),
                    CHHapticEventParameter(parameterID: .hapticSharpness, value: Float(tap.sharpness)),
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

    func wake() {
        idle?.invalidate()
        idle = Timer.scheduledTimer(withTimeInterval: KeyboardFeel.staysAwake, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.rest() }
        }
        guard !isRunning, !isStarting, CHHapticEngine.capabilitiesForHardware().supportsHaptics else { return }
        if engine == nil { engine = make() }
        isStarting = true
        engine?.start { @Sendable [weak self] error in
            Task { @MainActor in
                guard let self else { return }
                self.isStarting = false
                self.isRunning = error == nil
                if error != nil { self.drop() }
            }
        }
    }

    func rest() {
        idle?.invalidate()
        idle = nil
        isRunning = false
        engine?.stop()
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
