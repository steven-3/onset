import AudioToolbox
import UIKit

/// What the hand feels and the ear hears. iOS plays no haptic without Full Access.
///
/// The Taptic Engine takes some 50 ms to wake up. So each key keeps it awake for the next one, and
/// about two seconds after the last key iOS lets it rest, as with Apple’s keyboard.
final class KeyboardFeel {
    private unowned let view: UIView
    private lazy var medium = UIImpactFeedbackGenerator(style: .medium, view: view)
    private lazy var light = UIImpactFeedbackGenerator(style: .light, view: view)
    private lazy var rigid = UIImpactFeedbackGenerator(style: .rigid, view: view)
    private lazy var soft = UIImpactFeedbackGenerator(style: .soft, view: view)
    private lazy var selection = UISelectionFeedbackGenerator(view: view)
    private lazy var notice = UINotificationFeedbackGenerator(view: view)

    var keysTap = false
    /// iOS plays the clicks for delete and space only with Full Access.
    var hasFullAccess = false
    var playsClicks = true

    init(_ view: UIView) { self.view = view }

    /// The keyboard is there: the first key should not wait for the engine.
    func wake() { if keysTap { light.prepare() } }

    func play(_ press: KeyPress) {
        if keysTap {
            let tap = press.tap
            switch tap.touch {
            case .light: light.impactOccurred(intensity: tap.strength)
            case .round: soft.impactOccurred(intensity: tap.strength)
            case .crisp: rigid.impactOccurred(intensity: tap.strength)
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
