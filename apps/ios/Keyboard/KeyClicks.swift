import AudioToolbox
import UIKit

/// The three sounds of Apple’s keyboard, by their numbers in iOS. iOS plays its own sounds at the
/// level it means for them, as loud as the ringer is set and silent when the phone is. A copy of the
/// same file, played as a sound of ours, came out many times louder and did not follow the ringer.
final class KeyClicks {
    /// The iPhone’s own switch for keyboard sounds.
    private var isOn = true
    /// Off the main thread: the sound service may keep its caller waiting.
    private static let sounds = DispatchQueue(label: "app.onset.key-clicks", qos: .userInteractive)

    /// Before the first key. The switch can only change while the keyboard is away.
    func prepare() {
        // As `playInputClick` reads it: on unless it was turned off.
        var isSet: DarwinBoolean = false
        let value = CFPreferencesGetAppBooleanValue(
            "keyboard-audio" as CFString, "com.apple.preferences.sounds" as CFString, &isSet)
        isOn = value || !isSet.boolValue
    }

    /// Without Full Access iOS lets a keyboard play the click of a letter and no other.
    func play(_ click: KeyPress.Click, hasFullAccess: Bool) {
        switch click {
        case .delete where hasFullAccess: play(1155)
        case .modifier where hasFullAccess: play(1156)
        default: UIDevice.current.playInputClick()
        }
    }

    private func play(_ id: SystemSoundID) {
        guard isOn else { return }
        Self.sounds.async { AudioServicesPlaySystemSound(id) }
    }
}
