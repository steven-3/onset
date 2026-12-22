import CoreGraphics
import Foundation

/// What the keys can show.
enum KeyLayer: Equatable, Sendable {
    /// The two rows under the bar in the compact keyboard.
    case compact
    case letters, numbers, symbols
}

/// What a touch on the keys meant. The key surface decides which key; it never edits text.
enum KeyEvent: Equatable, Sendable {
    /// `candidates` are the letters near the touch with how likely each is, best first, for
    /// autocorrection.
    case character(String, candidates: [String: Double])
    case space
    case returnKey
    case deleteCharacter
    case deleteWord
    /// The finger moved along the space bar.
    case moveCursor(by: Int)
    /// A swipe across the letters, in points of the key surface. `isFinal` when the finger lifts.
    case swipe([CGPoint], isFinal: Bool)
    case show(KeyLayer)
    /// The Compact key, or ABC in the compact keyboard.
    case resize(KeyboardSize)
}

/// One change to the text before the cursor.
struct TextEdit: Equatable, Sendable {
    var delete = 0
    var insert = ""
}

struct Suggestion: Equatable, Sendable, Identifiable {
    var text: String
    /// What the user typed, offered in quotes because space would correct it.
    var isVerbatim = false
    var id: String { (isVerbatim ? "=" : "") + text }
}

/// Turns key events into text: capitals, autocorrection, the double-space full stop, swipes and
/// suggestions. Knows nothing about UIKit, so its tests run on the Mac.
protocol Typing: AnyObject {
    /// The best words for what stands before the cursor, best first.
    var suggestions: [Suggestion] { get }
    var isShifted: Bool { get }
    var isCapsLocked: Bool { get }

    func edit(for event: KeyEvent, before: String, after: String) -> TextEdit
    func edit(choosing suggestion: Suggestion, before: String) -> TextEdit
    /// The cursor or the text changed in a way no key caused.
    func contextChanged(before: String, after: String)
}
