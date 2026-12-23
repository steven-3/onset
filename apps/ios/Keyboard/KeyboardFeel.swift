import UIKit

/// What the hand feels and the ear hears. iOS plays no haptic without Full Access.
final class KeyboardFeel {
    private unowned let view: UIView
    private lazy var medium = UIImpactFeedbackGenerator(style: .medium, view: view)
    private lazy var light = UIImpactFeedbackGenerator(style: .light, view: view)
    private lazy var soft = UIImpactFeedbackGenerator(style: .soft, view: view)
    private lazy var selection = UISelectionFeedbackGenerator(view: view)
    private lazy var notice = UINotificationFeedbackGenerator(view: view)
    private let preferences = Preferences()
    private let taps = KeyTaps()
    private let clicks = KeyClicks()

    var keysTap = false
    var hasFullAccess = false
    var playsClicks = true

    init(_ view: UIView) { self.view = view }

    /// The keyboard is there: the first key should wait for nothing.
    func wake() {
        if keysTap { taps.wake() }
        if playsClicks, hasFullAccess { clicks.prepare() }
    }

    /// The keyboard went away.
    func rest() { taps.rest() }

    func play(_ press: KeyPress) {
        if keysTap { taps.play((preferences.feelOnTrial ?? .standard).tap(press)) }
        guard playsClicks, let click = press.click else { return }
        // The one sound a keyboard may play without Full Access.
        if hasFullAccess { clicks.play(click) } else { UIDevice.current.playInputClick() }
    }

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
