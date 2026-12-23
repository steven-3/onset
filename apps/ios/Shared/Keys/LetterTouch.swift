import CoreGraphics
import Foundation

/// Which letter a touch means, and what else it could have been.
nonisolated struct LetterTouch: Equatable {
    var letter: Int
    /// For autocorrection: the letters near the touch, 1 for one hit in the middle.
    var candidates: [String: Double]

    /// How far a likely letter may reach into its neighbour: 6.5 points beside it, 10.5 above or
    /// below it, as on Apple’s keyboard.
    static let mostHelpBeside: Float = 1.53, mostHelp: Float = 2.15

    /// `point` in keys, on the letters. `odds` are the chances of the next letter, or empty.
    init(at point: CGPoint, odds: [Float] = []) {
        let costs = Tap.costs(x: Float(point.x), y: Float(point.y))
        let nearest = costs.indices.min { costs[$0] < costs[$1] } ?? 0
        letter = nearest
        if odds.count == 26 {
            var best = costs[nearest]
            for other in costs.indices where other != nearest && costs[other] < Self.mostHelp {
                let most = KeyGrid.y[other] == KeyGrid.y[nearest] ? Self.mostHelpBeside : Self.mostHelp
                let help = 0.5 * log((odds[other] + 1e-4) / (odds[nearest] + 1e-4))
                let cost = costs[other] - min(most, max(0, help))
                if cost < best { (best, letter) = (cost, other) }
            }
        }
        candidates = [:]
        candidates.reserveCapacity(9)
        for (index, cost) in costs.enumerated() where cost < Tap.far {
            candidates[Letters.character(index)] = Double(exp(-cost))
        }
    }
}
