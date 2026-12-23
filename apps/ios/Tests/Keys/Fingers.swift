import CoreGraphics
import Foundation
@testable import Onset

/// Random numbers that are the same on every run.
struct Dice: RandomNumberGenerator {
    private var state: UInt64
    init(seed: UInt64) { state = seed }

    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }

    /// A normal number around 0.
    mutating func normal() -> Double {
        (-2 * log(Double.random(in: 1e-12..<1, using: &self))).squareRoot()
            * cos(2 * .pi * Double.random(in: 0..<1, using: &self))
    }
}

/// A hand in a hurry. At 1 it misses the keys of a swipe by a quarter of a key and rounds corners.
struct SloppyFinger {
    private var dice: Dice
    private let sloppiness: Double

    init(seed: UInt64, sloppiness: Double) {
        dice = Dice(seed: seed)
        self.sloppiness = sloppiness
    }

    mutating func tap(_ letter: Int, scatter: Double) -> CGPoint {
        let centre = KeyGrid.centre(of: letter)
        return CGPoint(x: centre.x + scatter * dice.normal(), y: centre.y + scatter * 0.8 * dice.normal())
    }

    /// How far a thumb lands from the middle of a key, in points. `across` and `down` are the hand’s own.
    mutating func miss(scatter: Double, across: Double, down: Double) -> CGPoint {
        CGPoint(x: across + scatter * 39.6 * dice.normal(), y: down + scatter * 0.8 * 54 * dice.normal())
    }

    mutating func swipe(_ word: String) -> [SwipePoint] {
        // The whole hand sits a little off, and each key is missed on its own.
        let shift = CGPoint(x: 0.12 * sloppiness * dice.normal(), y: 0.10 * sloppiness * dice.normal())
        var stops: [CGPoint] = [], last = -1
        for letter in Letters.of(word)! where letter != last {
            let stop = tap(letter, scatter: 0.26 * sloppiness)
            stops.append(CGPoint(x: stop.x + shift.x, y: stop.y + shift.y))
            last = letter
        }
        // Now and then the finger runs past a key before it turns.
        for index in stops.indices.dropFirst() where Double.random(in: 0..<1, using: &dice) < 0.25 * sloppiness {
            let back = stops[index - 1], way = hypot(stops[index].x - back.x, stops[index].y - back.y)
            guard way > 0.5 else { continue }
            stops[index].x += (stops[index].x - back.x) / way * 0.35 * sloppiness
            stops[index].y += (stops[index].y - back.y) / way * 0.35 * sloppiness
        }

        var raw = [stops[0]]
        for (from, to) in zip(stops, stops.dropFirst()) {
            let speed = 0.24 * exp(0.35 * sloppiness * dice.normal())
            let steps = max(3, Int(hypot(to.x - from.x, to.y - from.y) / speed))
            for step in 1...steps {
                let part = (1 - cos(CGFloat(step) / CGFloat(steps) * .pi)) / 2
                raw.append(CGPoint(x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part))
            }
        }
        // Corners are cut by following the path from a little behind.
        let lag = 0.45 * min(1.3, sloppiness)
        var at = raw[0], path: [SwipePoint] = []
        for (index, point) in raw.enumerated() {
            at.x += (point.x - at.x) * (1 - lag)
            at.y += (point.y - at.y) * (1 - lag)
            path.append(SwipePoint(x: at.x + 0.025 * sloppiness * dice.normal(), y: at.y + 0.025 * sloppiness * dice.normal(),
                                   time: Double(index) * 0.0167))
        }
        return path
    }
}

/// A swipe someone made on their own phone, packed by `scripts/ios-words/swipes.py`.
struct HumanSwipe {
    var word: String
    var before: String
    var path: [SwipePoint]

    static func all() throws -> [HumanSwipe] {
        let data = try Data(contentsOf: URL(filePath: #filePath).deletingLastPathComponent().appending(path: "human-swipes.bin"))
        var at = 0
        func number<T: FixedWidthInteger>(_ type: T.Type) -> T {
            defer { at += MemoryLayout<T>.size }
            return data.withUnsafeBytes { T(littleEndian: $0.loadUnaligned(fromByteOffset: at, as: T.self)) }
        }
        func text() -> String {
            let count = Int(number(UInt8.self))
            defer { at += count }
            return String(decoding: data[at..<at + count], as: UTF8.self)
        }
        return (0..<Int(number(UInt32.self))).map { _ in
            HumanSwipe(word: text(), before: text(), path: (0..<Int(number(UInt16.self))).map { _ in
                SwipePoint(x: CGFloat(number(Int16.self)) / 1000, y: CGFloat(number(Int16.self)) / 1000,
                           time: Double(number(UInt16.self)) / 1000)
            })
        }
    }
}
