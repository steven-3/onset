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

/// Every number of how a key feels and sounds.
///
/// They are Apple’s, as far as they are known: each of its keys is one tap of Core Haptics and one
/// short sound, described by files of iOS that others have read on iPhones and published. Its other
/// keys differ from a letter by less than a finger can tell, so here all but space are a letter.
nonisolated enum KeyFeel: String, CaseIterable, Sendable {
    /// Apple’s numbers as they stand in its files.
    case a = "A"
    /// The same tap 3 dB stronger. Apple’s keyboard plays its taps in a range that iOS keeps from
    /// apps, and on one iPhone 17 that range is this much stronger than the one apps get.
    case b = "B"

    static let standard = a

    struct Tap: Equatable, Sendable {
        var strength: Float
        /// A sharper tap feels harder, a duller one rounder.
        var sharpness: Float
    }

    func tap(_ press: KeyPress) -> Tap {
        let loss: Float = self == .b ? 0.7 : 1
        return switch press {
        // Apple’s is as weak but sharper, at 0.64. On an iPhone taps that sharp felt hard.
        case .space, .cursor: Tap(strength: 0.43 / loss, sharpness: 0.31)
        case .character, .returnKey, .delete, .deleteAgain, .deleteWords, .other, .accent:
            Tap(strength: 0.51 / loss, sharpness: 0.31)
        }
    }

    /// How much louder than as a plain system sound a click is played. Apple’s keyboard has its own
    /// volume for clicks, which stays higher than the system’s when the ringer is turned down. By
    /// ear, until it is measured: 4 dB.
    static let clickGain: Float = 1.6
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
