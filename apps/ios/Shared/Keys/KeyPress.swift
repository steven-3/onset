import CoreGraphics

/// A press as the ear and the hand tell it apart. Apple’s keyboard has the same kinds: its feedback
/// generator names text, separator, deletion, repeated and rapid deletion, candidate and other.
enum KeyPress: CaseIterable, Sendable {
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
    enum Click: Sendable { case letter, delete, modifier }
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

/// How a key feels in the hand, "Feel of the keys" in Settings.
///
/// Nobody can feel this in a simulator, so there are three to compare on a phone. ONCE THE USER HAS
/// CHOSEN, ALL BUT ONE GO: this type, its setting `key_feel` and the feel’s code in `KeyboardFeel`.
enum KeyFeel: String, CaseIterable, Sendable {
    /// iOS’s light impact, the same for every key.
    case light
    /// iOS’s rigid impact at half strength.
    case crisp
    /// Core Haptics, with a feel of its own for letters, space, delete and the rest.
    case detailed

    struct Tap: Equatable, Sendable {
        var strength: CGFloat
        /// Only `detailed` can make a tap duller or sharper.
        var sharpness: CGFloat = 0.5
    }

    /// Apple’s own strengths lie between 0.9 and 1 of patterns that only iOS has. Ours are guesses
    /// until a hand has judged them.
    func tap(for press: KeyPress) -> Tap {
        switch self {
        case .light: Tap(strength: press.isSlight ? 0.6 : 1)
        case .crisp: Tap(strength: press.isSlight ? 0.3 : 0.5)
        case .detailed:
            switch press {
            case .character: Tap(strength: 0.55, sharpness: 0.6)
            case .space, .returnKey: Tap(strength: 0.6, sharpness: 0.4)
            case .delete: Tap(strength: 0.6, sharpness: 0.7)
            case .deleteAgain: Tap(strength: 0.4, sharpness: 0.7)
            case .deleteWords: Tap(strength: 0.65, sharpness: 0.5)
            case .other: Tap(strength: 0.5, sharpness: 0.5)
            case .accent: Tap(strength: 0.35, sharpness: 0.7)
            case .cursor: Tap(strength: 0.6, sharpness: 0.3)
            }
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

private extension KeyPress {
    /// They come many times a second.
    var isSlight: Bool { self == .deleteAgain || self == .accent }
}
