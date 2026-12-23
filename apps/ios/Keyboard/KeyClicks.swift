import AudioToolbox
import AVFAudio
import UIKit

/// The three sounds of Apple’s keyboard, all played the same way: as system sounds, so they are
/// silent when the phone is, follow its ringer and never touch the audio of a dictation.
///
/// Apple’s keyboard plays them a little louder than iOS plays them for others, and iOS has no volume
/// for a system sound. So the keyboard makes a louder copy of each from the file on this iPhone.
final class KeyClicks {
    private var louder: [KeyPress.Click: SystemSoundID] = [:]
    /// The iPhone’s own switch for keyboard sounds.
    private var isOn = true
    private var isPrepared = false
    /// Off the main thread: the sound service may keep its caller waiting.
    private static let sounds = DispatchQueue(label: "app.onset.key-clicks", qos: .userInteractive)

    /// Before the first key. The switch can only change while the keyboard is away.
    func prepare() {
        // As `playInputClick` reads it: on unless it was turned off.
        var isSet: DarwinBoolean = false
        let value = CFPreferencesGetAppBooleanValue(
            "keyboard-audio" as CFString, "com.apple.preferences.sounds" as CFString, &isSet)
        isOn = value || !isSet.boolValue
        guard !isPrepared else { return }
        isPrepared = true
        Self.sounds.async { [weak self] in
            var made: [KeyPress.Click: SystemSoundID] = [:]
            for click in KeyPress.Click.allCases { made[click] = Self.copy(click.sound.file) }
            Task { @MainActor [made] in self?.louder = made }
        }
    }

    func play(_ click: KeyPress.Click) {
        guard isOn else { return }
        let id = louder[click] ?? click.sound.id
        Self.sounds.async { AudioServicesPlaySystemSound(id) }
    }

    /// Nil where iOS keeps its file to itself. The plain system sound stands in.
    private nonisolated static func copy(_ name: String) -> SystemSoundID? {
        let source = URL(filePath: "/System/Library/Audio/UISounds/\(name).caf")
        let copy = URL.temporaryDirectory.appending(path: "louder-\(name).caf")
        guard (try? LouderSound.write(source, to: copy, gain: KeyFeel.clickGain)) != nil else { return nil }
        var id: SystemSoundID = 0
        return AudioServicesCreateSystemSoundID(copy as CFURL, &id) == kAudioServicesNoError ? id : nil
    }
}
