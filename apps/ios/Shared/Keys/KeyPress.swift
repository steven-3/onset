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

extension KeyPress {
    /// How it feels in the hand, played with Core Haptics.
    struct Tap: Equatable, Sendable {
        var strength: CGFloat
        /// A sharper tap feels harder, a duller one rounder.
        var sharpness: CGFloat
    }

    /// Letters, space, delete and the rest each have a feel of their own, as on Apple’s keyboard,
    /// whose patterns only iOS has. Chosen by hand on a phone.
    var tap: Tap {
        switch self {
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
