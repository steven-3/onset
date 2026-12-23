import CoreGraphics
import Foundation

/// Which key a tap is for. Every line between two keys moves towards the less likely one, as far as
/// Apple’s lines do and no further, so a tap in the middle of a key always gives that key. Measured
/// on Apple’s keyboard in the iOS 27.2 simulator.
struct KeyAim {
    var layout: KeyLayout
    /// Chances of the next letter, 0 for a, or empty when nothing is known.
    var letters: [Float] = []
    /// The chance that the word is over.
    var space: Float = 0

    /// How many points make a key e times less likely, beside it and below it: the scatter of a
    /// tap squared, over the way to the next key.
    static let across: CGFloat = 4.3, down: CGFloat = 4.9
    /// How far the line of a key that is no letter moves, in those units: 7.5 and 9 points.
    static let mostHelp: Float = 1.8

    /// Farther than this from the line, space and a letter are not mistaken for each other.
    private static let nearSpace: CGFloat = 8

    /// The key, and which letters the tap could have been. A letter close to space has " " among them,
    /// and space the letters it is close to. Nil over the bar.
    func key(at point: CGPoint) -> (key: Int, letter: LetterTouch?)? {
        guard let hit = layout.index(at: point) else { return nil }
        guard layout.layer == .letters else { return (hit, nil) }
        var touch = LetterTouch(at: layout.tapPoint(point), odds: letters)
        guard let letter = layout.index(of: .character(Letters.character(touch.letter))) else { return (hit, nil) }

        let chance = letters.count == 26 ? letters[touch.letter] * (1 - space) : 0.04
        var best: (key: Int, lead: CGFloat)?
        for other in others(around: point, on: hit) {
            let help = 0.5 * log((chance + 1e-3) / (likelihood(of: layout.keys[other].kind) + 1e-3))
            let depth = depth(of: point, in: other, from: letter)
            if layout.keys[other].kind == .space, abs(depth) < Self.nearSpace { touch.candidates[" "] = exp(depth) }
            let lead = depth - CGFloat(min(Self.mostHelp, max(-Self.mostHelp, help)))
            if lead >= 0, lead > best?.lead ?? -1 { best = (other, lead) }
        }
        guard let best else { return (letter, touch) }
        guard layout.keys[best.key].kind == .space, let near = touch.candidates.removeValue(forKey: " ") else { return (best.key, nil) }
        touch.candidates = touch.candidates.mapValues { $0 / near }
        return (best.key, touch)
    }

    /// The keys that are no letters where the tap is, or close to it.
    private func others(around point: CGPoint, on hit: Int) -> [Int] {
        guard layout.keys[hit].kind.letter != nil else { return [hit] }
        let across = CGFloat(Self.mostHelp) * Self.across
        return [CGPoint(x: point.x - across, y: point.y), CGPoint(x: point.x + across, y: point.y),
                CGPoint(x: point.x, y: point.y + Self.nearSpace * Self.down)]
            .compactMap(layout.index(at:)).filter { layout.keys[$0].kind.letter == nil }
    }

    /// How far inside a key the tap is, seen from the letter beside it or above it.
    private func depth(of point: CGPoint, in other: Int, from letter: Int) -> CGFloat {
        let area = layout.keys[other].touchArea, home = layout.keys[letter].touchArea
        if area.minY >= home.maxY - 1 { return (point.y - area.minY) / Self.down }
        return (area.minX >= home.maxX - 1 ? point.x - area.minX : area.maxX - point.x) / Self.across
    }

    /// Space depends on the word. The others are rare, and return is the worst to hit by mistake.
    private func likelihood(of kind: KeyKind) -> Float {
        switch kind {
        case .space: space
        case .delete: 0.002
        case .returnKey: 0
        default: 0.01
        }
    }
}
