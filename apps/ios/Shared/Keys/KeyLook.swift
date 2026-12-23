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

/// How long and how far a finger goes before it means something else. Seconds and points.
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
    static let optionsAfter: TimeInterval = 0.45
    static let cursorAfter: TimeInterval = 0.5
    static let pointsPerCharacter: CGFloat = 9
    /// The Compact key opens the list of keyboards.
    static let listAfter: TimeInterval = 0.5
    static let repeatAfter: TimeInterval = 0.5
    static let repeatEvery: TimeInterval = 0.1
    static let wordsAfter: TimeInterval = 2
    static let wordsEvery: TimeInterval = 0.3
    static let doubleTap: TimeInterval = 0.3
    /// Guesses while the finger still moves.
    static let guessEvery: TimeInterval = 0.07
    static let longestPath = 2048
    /// Space and return still count when the finger slides off this far.
    static let slack: CGFloat = 36
}
