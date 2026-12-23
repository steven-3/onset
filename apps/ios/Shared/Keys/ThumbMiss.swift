import CoreGraphics
import Foundation

/// How far from the middle of the keys the user’s thumbs land, learned on the phone.
///
/// It keeps three numbers for each of eight areas, four rows with a left and a right half: the sum
/// of the misses across, the sum down, and how many taps they are. No text, no letter and no time
/// can be read from them.
nonisolated struct ThumbMiss: Equatable, Sendable {
    /// Across, down and count, eight times.
    private(set) var numbers = [Float](repeating: 0, count: 24)

    /// As many taps as this pull the other way: nothing moves for the first few words.
    private static let doubt: Float = 40
    /// An old tap counts less with each new one, so another grip is learned within some hundred.
    private static let fading: Float = 0.998
    /// So little that a tap in the middle of a key stays on it, whatever is likely.
    private static let most = CGSize(width: 7, height: 11)
    /// Farther than this from its key a tap was no miss but another word.
    private static let farthest = CGSize(width: 32, height: 40)

    init() {}

    /// Nil for anything but numbers this type wrote.
    init?(_ stored: [Float]) {
        guard stored.count == 24, stored.allSatisfy(\.isFinite), stride(from: 2, to: 24, by: 3).allSatisfy({ stored[$0] >= 0 }) else { return nil }
        numbers = stored
    }

    /// What to take off a tap. `area` is the one it fell into.
    func miss(in area: Int) -> CGSize {
        var all: (x: Float, y: Float, n: Float) = (0, 0, Self.doubt)
        for at in stride(from: 0, to: 24, by: 3) { all.x += numbers[at]; all.y += numbers[at + 1]; all.n += numbers[at + 2] }
        // An area leans on the whole keyboard until it has taps of its own.
        let whole = (x: all.x / all.n, y: all.y / all.n), at = area * 3, n = numbers[at + 2] + Self.doubt
        let x = CGFloat((numbers[at] + whole.x * Self.doubt) / n), y = CGFloat((numbers[at + 1] + whole.y * Self.doubt) / n)
        return CGSize(width: min(max(x, -Self.most.width), Self.most.width), height: min(max(y, -Self.most.height), Self.most.height))
    }

    mutating func learn(_ miss: CGSize, in area: Int) {
        guard abs(miss.width) < Self.farthest.width, abs(miss.height) < Self.farthest.height else { return }
        let at = area * 3
        numbers[at] = numbers[at] * Self.fading + Float(miss.width)
        numbers[at + 1] = numbers[at + 1] * Self.fading + Float(miss.height)
        numbers[at + 2] = numbers[at + 2] * Self.fading + 1
    }
}
