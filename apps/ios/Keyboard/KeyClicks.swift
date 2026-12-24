import AudioToolbox
import UIKit

/// The three sounds of Apple’s keyboard, from the files on this iPhone and at a volume of ours.
///
/// iOS plays its own key click a little quieter for others than Apple’s keyboard plays it, and has no
/// volume for a system sound. So the keyboard makes a copy of each file at the volume it wants.
/// They are system sounds all the same: they never touch the audio of a dictation.
final class KeyClicks {
    private var copies: [KeyPress.Click: SystemSoundID] = [:]
    /// The volume the copies have, or are being made with.
    private var level: Int?
    /// The iPhone’s own switch for keyboard sounds.
    private var isOn = true
    /// Off the main thread: the sound service may keep its caller waiting.
    private static let sounds = DispatchQueue(label: "app.onset.key-clicks", qos: .userInteractive)

    /// Before the first key. The switch can only change while the keyboard is away.
    func prepare(level: Int) {
        // As `playInputClick` reads it: on unless it was turned off.
        var isSet: DarwinBoolean = false
        let value = CFPreferencesGetAppBooleanValue(
            "keyboard-audio" as CFString, "com.apple.preferences.sounds" as CFString, &isSet)
        isOn = value || !isSet.boolValue
        copy(at: level)
    }

    /// Without Full Access iOS lets a keyboard play the click of a letter and no other.
    func play(_ click: KeyPress.Click, level: Int, hasFullAccess: Bool) {
        guard hasFullAccess else { return UIDevice.current.playInputClick() }
        guard isOn else { return }
        copy(at: level)
        let id = copies[click] ?? click.sound.id
        Self.sounds.async { AudioServicesPlaySystemSound(id) }
    }

    private func copy(at level: Int) {
        guard level != self.level else { return }
        self.level = level
        let old = Array(copies.values)
        Self.sounds.async { [weak self] in
            var made: [KeyPress.Click: SystemSoundID] = [:]
            for click in KeyPress.Click.allCases { made[click] = Self.copy(click.sound.file, level: level) }
            Task { @MainActor [made] in
                guard let self, self.level == level else { return }
                self.copies = made
                // Not before the last of them was heard.
                Self.sounds.asyncAfter(deadline: .now() + 1) { old.forEach { AudioServicesDisposeSystemSoundID($0) } }
            }
        }
    }

    /// Nil where iOS keeps its file to itself. The plain system sound stands in.
    private nonisolated static func copy(_ name: String, level: Int) -> SystemSoundID? {
        let source = URL(filePath: "/System/Library/Audio/UISounds/\(name).caf")
        let copy = URL.temporaryDirectory.appending(path: "\(name)-\(level).caf")
        guard (try? ScaledSound.write(source, to: copy, gain: KeyFeel.gain(level: level))) != nil else { return nil }
        var id: SystemSoundID = 0
        return AudioServicesCreateSystemSoundID(copy as CFURL, &id) == kAudioServicesNoError ? id : nil
    }
}
