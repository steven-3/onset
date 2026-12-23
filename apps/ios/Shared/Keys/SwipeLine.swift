import Foundation

/// The line a finger drew, to lay beside the straight line through the letters of a word.
///
/// The model reads one place at a time, so it forgives a word that leaves out a whole corner of the
/// swipe. This looks at the swipe as one shape.
nonisolated struct SwipeLine {
    /// Places along the line, evenly spaced from the first to the last.
    static let places = 32
    private var x = [Float](repeating: 0, count: places)
    private var y = [Float](repeating: 0, count: places)

    init(_ path: [SwipePoint]) {
        guard let first = path.first else { return }
        var way: Float = 0
        for (from, to) in zip(path, path.dropFirst()) { way += Self.length(from, to) }
        let stride = way / Float(Self.places - 1)
        var place = 0, passed: Float = 0
        for (from, to) in zip(path, path.dropFirst()) {
            let length = Self.length(from, to)
            while place < Self.places, length > 0, Float(place) * stride <= passed + length {
                let part = (Float(place) * stride - passed) / length
                x[place] = Float(from.x) + Float(to.x - from.x) * part
                y[place] = Float(from.y) + Float(to.y - from.y) * part
                place += 1
            }
            passed += length
        }
        // What rounding left over at the end, or a finger that never moved.
        let end = path.last ?? first
        while place < Self.places {
            (x[place], y[place]) = (Float(end.x), Float(end.y))
            place += 1
        }
    }

    /// The most the two lines are apart, in keys, when both are walked from end to end at an even
    /// speed. `letters` has no letter twice in a row.
    func distance(to letters: [Int]) -> Float {
        guard let first = letters.first else { return 0 }
        var way: Float = 0
        for (from, to) in zip(letters, letters.dropFirst()) { way += Self.length(from, to) }
        let stride = way / Float(Self.places - 1)
        var leg = 0, passed: Float = 0, most: Float = 0
        var length = letters.count > 1 ? Self.length(first, letters[1]) : 0
        for place in 0..<Self.places {
            let target = Float(place) * stride
            while leg + 2 < letters.count, passed + length < target {
                passed += length
                leg += 1
                length = Self.length(letters[leg], letters[leg + 1])
            }
            let from = letters[leg], to = letters[min(leg + 1, letters.count - 1)]
            let part = length > 0 ? min(1, (target - passed) / length) : 0
            let dx = KeyGrid.x[from] + (KeyGrid.x[to] - KeyGrid.x[from]) * part - x[place]
            let dy = KeyGrid.y[from] + (KeyGrid.y[to] - KeyGrid.y[from]) * part - y[place]
            most = max(most, dx * dx + dy * dy)
        }
        return most.squareRoot()
    }

    private static func length(_ a: SwipePoint, _ b: SwipePoint) -> Float { Float(hypot(b.x - a.x, b.y - a.y)) }
    private static func length(_ a: Int, _ b: Int) -> Float {
        let dx = KeyGrid.x[b] - KeyGrid.x[a], dy = KeyGrid.y[b] - KeyGrid.y[a]
        return (dx * dx + dy * dy).squareRoot()
    }
}
