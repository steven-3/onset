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

    /// A finger that only slipped keeps its letter up, and no line flashes behind it.
    func whileSlipping(_ path: [SwipePoint], in layout: KeyLayout) -> KeyLook {
        guard isSwiping, let first = path.first else { return self }
        let start = layout.viewPoint(CGPoint(x: first.x, y: first.y))
        let isFar = path.contains {
            let point = layout.viewPoint(CGPoint(x: $0.x, y: $0.y))
            return hypot(point.x - start.x, point.y - start.y) > KeyTiming.swipeShows
        }
        guard !isFar, let key = layout.index(at: start) else { return self }
        var look = self
        look.isSwiping = false
        look.popover = key
        look.pressed.insert(key)
        return look
    }
}

/// How long and how far a finger goes before it means something else. Seconds and points.
enum KeyTiming {
    static let swipeStart: CGFloat = 12
    /// Until a swipe is this far from its start it still looks like a tap: about where Apple’s
    /// keyboard lets go of the letter.
    static let swipeShows: CGFloat = 30
    /// A popover stays this long after its finger, so that a fast tap shows it too.
    static let popoverStays: TimeInterval = 0.05
    static let optionsAfter: TimeInterval = 0.45
    static let cursorAfter: TimeInterval = 0.3
    static let pointsPerCharacter: CGFloat = 9
    /// The Compact key opens the list of keyboards.
    static let listAfter: TimeInterval = 0.5
    static let repeatAfter: TimeInterval = 0.4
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
