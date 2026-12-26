import AppKit
import InflectCore

extension HotkeyBinding {
    var display: String { formatHotkeySymbols(binding: self) }
}

enum Shortcut {
    /// The key by its place, because that is what the shortcut listens for.
    static func parse(_ keyCode: UInt16, flags: NSEvent.ModifierFlags) -> HotkeyBinding? {
        guard let key = hotkeyKeyName(keyCode: keyCode) else { return nil }
        let pairs: [(NSEvent.ModifierFlags, String)] = [
            (.control, "Control"), (.option, "Option"), (.shift, "Shift"), (.command, "Command"), (.function, "Fn")
        ]
        // macOS sets Fn for these keys by itself.
        let ownFn = key.count > 1 && !["Space", "Tab"].contains(key) && flags.contains(.function)
        let modifiers = pairs.compactMap { flags.contains($0.0) && !($0.0 == .function && ownFn) ? $0.1 : nil }
        return try? parseHotkeyBinding(input: (modifiers + [key]).joined(separator: "+"))
    }

    static func modifier(_ event: NSEvent) -> HotkeyBinding? {
        let keys: [UInt16: (NSEvent.ModifierFlags, String)] = [
            54: (.command, "Right Command"), 55: (.command, "Left Command"),
            56: (.shift, "Left Shift"), 60: (.shift, "Right Shift"),
            58: (.option, "Left Option"), 61: (.option, "Right Option"),
            59: (.control, "Left Control"), 62: (.control, "Right Control"), 63: (.function, "Fn")
        ]
        guard let (flag, name) = keys[event.keyCode], event.modifierFlags.contains(flag) else { return nil }
        return try? parseHotkeyBinding(input: name)
    }
}
