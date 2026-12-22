import CoreGraphics
import Foundation

/// A finger's path as evenly spaced frames, the way the swipe model was trained to read it.
/// `scripts/ios-words/frames.py` is the same code in Python; a test holds the two together.
///
/// Positions are in keys: x 0 is the middle of q and 9 of p, y 0 is the top row of letters.
nonisolated struct SwipeFrames {
    static let spacing: Float = 0.25
    /// A resting finger makes frames too, one key’s worth in this many seconds.
    static let restingKey: Float = 0.4
    static let most = 128

    struct Frame {
        var x: Float, y: Float
        /// 1 when the finger was moving all the time, 0 when it rested.
        var movement: Float
    }

    private(set) var frames: [Frame] = []
    private var steps: [(way: Float, moved: Float)] = []

    init() {
        frames.reserveCapacity(Self.most)
        steps.reserveCapacity(1024)
    }

    mutating func fill(from path: [SwipePoint]) {
        frames.removeAll(keepingCapacity: true)
        steps.removeAll(keepingCapacity: true)
        guard let first = path.first else { return }

        var way: Float = 0, moved: Float = 0
        var last = first
        for point in path {
            let distance = Float(hypot(point.x - last.x, point.y - last.y))
            moved += distance
            way += distance + min(0.4, max(0, Float(point.time - last.time))) / Self.restingKey
            steps.append((way, moved))
            last = point
        }

        let count = min(Self.most, max(4, Int((way / Self.spacing).rounded(.up)) + 1))
        let stride = max(way / Float(count - 1), 1e-6)
        var index = 0, movedBefore: Float = 0
        for number in 0..<count {
            let target = min(way, Float(number) * stride)
            while index + 2 < path.count, steps[index + 1].way < target { index += 1 }
            let next = min(index + 1, path.count - 1)
            let span = steps[next].way - steps[index].way
            let part = span > 0 ? min(1, max(0, (target - steps[index].way) / span)) : 0
            let movedHere = steps[index].moved + (steps[next].moved - steps[index].moved) * part
            frames.append(Frame(
                x: Float(path[index].x) + Float(path[next].x - path[index].x) * part,
                y: Float(path[index].y) + Float(path[next].y - path[index].y) * part,
                movement: (movedHere - movedBefore) / stride))
            movedBefore = movedHere
        }
    }
}
