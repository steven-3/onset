import CoreGraphics
import Foundation

/// What the surface shows for the fingers on it, beside the plain keys.
struct KeyLook: Equatable {
    var pressed: Set<Int> = []
    /// The key whose character stands above the finger.
    var popover: Int?
    var options: KeyOptions?
    var isMovingCursor = false
    var isSwiping = false
}

/// How long and how far a finger goes before it means something else. Seconds and points. The holds,
/// the double taps, delete and the cursor go by Apple’s keyboard, measured in the iOS 27.2 simulator.
enum KeyTiming {
    /// Half a key. A thumb in a hurry slides that far while it lifts.
    static let swipeStart: CGFloat = 20
    /// A swipe that stays within this many keys was a tap: people’s shortest words go farther.
    static let tapReach: CGFloat = 0.9
    /// The same just behind a tapped letter, where nobody swipes a word.
    static let tapReachInWord: CGFloat = 1.9
    static let inWord: TimeInterval = 1
    /// A finger that slides this slowly to another key chose that one.
    static let slowSlide: TimeInterval = 0.35
    /// A popover stays this long after its finger, so that a fast tap shows it too.
    static let popoverStays: TimeInterval = 0.05
    static let optionsAfter: TimeInterval = 0.37
    static let cursorAfter: TimeInterval = 0.34
    /// A finger that held space this long and moved nothing typed a slow space, as in the middle of a sentence on Apple’s.
    static let slowSpace: TimeInterval = 0.52
    static let pointsPerCharacter: CGFloat = 5
    static let pointsPerLine: CGFloat = 16
    /// The emoji key opens the list of keyboards.
    static let listAfter: TimeInterval = 0.5
    static let repeatAfter: TimeInterval = 0.5
    static let repeatEvery: TimeInterval = 0.1
    /// Then two words at a time.
    static let wordsAfter: TimeInterval = 2.45
    static let wordsEvery: TimeInterval = 0.35
    /// Shift tapped twice within this stays on.
    static let doubleTap: TimeInterval = 0.3
    /// Two spaces within this make a full stop.
    static let doubleSpace: TimeInterval = 1.22
    /// Shift held longer than this was not tapped.
    static let heldShift: TimeInterval = 0.3
    /// Guesses while the finger still moves.
    static let guessEvery: TimeInterval = 0.07
    static let longestPath = 2048
    /// Space and return still count when the finger slides off this far.
    static let slack: CGFloat = 36
}
