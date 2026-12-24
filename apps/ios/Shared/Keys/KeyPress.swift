import Foundation

/// A press as the ear and the hand tell it apart. Apple’s keyboard has the same kinds: its feedback
/// generator names text, separator, deletion, repeated and rapid deletion, candidate and other.
nonisolated enum KeyPress: CaseIterable, Sendable {
    case character
    case space, returnKey
    case delete, deleteAgain, deleteWords
    /// Shift, 123, emoji and the rest that write nothing.
    case other
    /// The row of accents opened, or the finger chose another one in it.
    case accent
    /// Space was held and moves the cursor now.
    case cursor

    /// The three sounds of Apple’s keyboard.
    enum Click: CaseIterable, Sendable { case letter, delete, modifier }
    /// Nil where Apple’s keyboard is silent.
    var click: Click? {
        switch self {
        case .character: .letter
        case .delete, .deleteAgain, .deleteWords: .delete
        case .space, .returnKey, .other: .modifier
        case .accent, .cursor: nil
        }
    }
}

/// How a key feels and sounds: one tap of Core Haptics, the same for all but space, and one click.
///
/// Apple’s own files say 0.51 and 0.31 for a letter (published by people who read them on iPhones).
/// From an app those numbers felt too strong in the hand, and 0.3 a little too weak.
nonisolated enum KeyFeel {
    struct Tap: Equatable, Sendable {
        var strength: Float
        /// A sharper tap feels harder, a duller one rounder.
        var sharpness: Float
    }

    static let strength: Float = 0.36
    static let strengths: ClosedRange<Float> = 0.1...0.6

    /// The volume of a click, in steps of 1 dB. Apple’s keyboard plays its own at 0.18 to 0.45 of the
    /// file, by the ringer. 14 is a quarter of it. At 30 it was far too loud.
    static let clickLevel = 14
    static let clickLevels = 1...26
    static func gain(level: Int) -> Float { pow(10, Float(level - clickLevels.upperBound) / 20) }

    static func tap(_ press: KeyPress, strength: Float = strength) -> Tap {
        switch press {
        case .space, .cursor: Tap(strength: strength * 0.75, sharpness: 0.25)
        case .character, .returnKey, .delete, .deleteAgain, .deleteWords, .other, .accent:
            Tap(strength: strength, sharpness: 0.25)
        }
    }
}

nonisolated extension KeyPress.Click {
    /// The system sound, and the file iOS has it in.
    var sound: (id: UInt32, file: String) {
        switch self {
        case .letter: (1104, "key_press_click")
        case .delete: (1155, "key_press_delete")
        case .modifier: (1156, "key_press_modifier")
        }
    }
}

extension KeyKind {
    /// What a finger on this key sounds and feels like.
    var press: KeyPress {
        switch self {
        case .character: .character
        case .space: .space
        case .returnKey: .returnKey
        case .delete: .delete
        case .shift, .layer, .resize, .emoji, .globe: .other
        }
    }
}
