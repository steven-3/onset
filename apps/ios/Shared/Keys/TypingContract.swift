import CoreGraphics
import Foundation

/// What the keys can show.
enum KeyLayer: Hashable, Sendable {
    /// The two rows under the bar in the compact keyboard.
    case compact
    case letters, numbers, symbols
}

/// What a touch on the keys meant. The key surface decides which key; it never edits text.
enum KeyEvent: Equatable, Sendable {
    /// `candidates` are the letters near the touch, and " " when space is, with how likely each is,
    /// for autocorrection. A space close to letters comes this way too.
    case character(String, candidates: [String: Double])
    case space
    case returnKey
    case deleteCharacter
    case deleteWord
    /// The finger moved along the space bar.
    case moveCursor(by: Int)
    /// It moved up or down from there: so many lines.
    case moveLines(Int)
    /// Shift was tapped, or tapped twice to stay on.
    case shift(isOn: Bool, isLocked: Bool)
    /// A swipe across the letters, in keys, so it means the same at every width and lying down.
    /// `isFinal` when the finger lifts. Before that it only changes the suggestions.
    case swipe([SwipePoint], isFinal: Bool)
    case show(KeyLayer)
    /// ABC in the compact keyboard.
    case resize(KeyboardSize)
    /// The emoji should take the place of the keys.
    case emoji

    var isSpace: Bool {
        switch self {
        case .space, .character(" ", _): true
        default: false
        }
    }
}

/// One change to the text before the cursor.
struct TextEdit: Equatable, Sendable {
    var delete = 0
    var insert = ""

    /// What to do one after the other, a return on its own: apps send or search on "\n" alone.
    var steps: [TextEdit] {
        guard insert.hasSuffix("\n"), delete > 0 || insert.count > 1 else { return [self] }
        return [TextEdit(delete: delete, insert: String(insert.dropLast())), TextEdit(insert: "\n")]
    }
}

struct Suggestion: Equatable, Sendable, Identifiable {
    var text: String
    /// What the user typed, offered in quotes because space would correct it.
    var isVerbatim = false
    /// What space would put in its place.
    var isNext = false
    var id: String { (isVerbatim ? "=" : "") + text }
}

/// Turns key events into text: capitals, autocorrection, the double-space full stop, swipes and
/// suggestions. Knows nothing about UIKit, so its tests run on the Mac.
protocol Typing: AnyObject {
    /// The best words for what stands before the cursor, best first.
    var suggestions: [Suggestion] { get }
    var isShifted: Bool { get }
    var isCapsLocked: Bool { get }
    /// How likely each letter is to come next, 0 for a. Lets a key reach a little into its
    /// neighbour. Empty when nothing is known.
    var nextLetters: [Float] { get }
    /// How likely the word is over, so that space comes next.
    var nextSpace: Float { get }
    /// The letters of the word that space just ended, as they were meant, one for each tap. Empty
    /// after anything else, and when the taps were too many or too few. Tells how the thumbs miss.
    var meantLetters: [Int] { get }

    func edit(for event: KeyEvent, before: String, after: String) -> TextEdit
    func edit(choosing suggestion: Suggestion, before: String) -> TextEdit
    /// The cursor or the text changed in a way no key caused.
    func contextChanged(before: String, after: String)
}

extension Typing {
    var nextLetters: [Float] { [] }
    var nextSpace: Float { 0 }
    var meantLetters: [Int] { [] }
}
