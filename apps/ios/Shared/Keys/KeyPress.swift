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
    /// How it feels in the hand: one of iOS’s own impacts, and how strong.
    struct Tap: Equatable, Sendable {
        enum Touch: Sendable { case light, round, crisp }
        var touch = Touch.light
        var strength: CGFloat = 1
    }

    /// Letters are iOS’s light impact. The other keys differ from them just enough to tell, and none
    /// is harder. Judged by hand on an iPhone, where sharper taps of our own felt too hard.
    var tap: Tap {
        switch self {
        case .character, .deleteWords: Tap()
        case .space, .returnKey: Tap(touch: .round)
        case .delete: Tap(touch: .crisp, strength: 0.4)
        case .other: Tap(strength: 0.75)
        // They come many times a second.
        case .deleteAgain, .accent: Tap(strength: 0.6)
        case .cursor: Tap(touch: .round, strength: 0.6)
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
