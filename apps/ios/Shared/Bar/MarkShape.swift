import SwiftUI

/// Onset’s mark, and on the way to `opening` = 1 the first three bars of the waveform: each shard
/// folds into a line and grows round caps.
nonisolated struct MarkShape: Shape {
    var opening: CGFloat
    /// Height of the mark itself. The bars use the height of the rectangle.
    var height: CGFloat = 18
    /// Each shard’s height, for the slow turn while the words are rewritten.
    var breath: [CGFloat] = [1, 1, 1]
    /// How wide a bar is, and how far apart two are.
    static let bar: CGFloat = 3
    static let pitch: CGFloat = 5

    /// How loud the three bars look before there is any sound.
    static let firstLevels: [Float] = [0.5, 0.8, 0.6]
    static let aspect: CGFloat = 31.0 / 32

    var animatableData: CGFloat {
        get { opening }
        set { opening = newValue }
    }

    /// The points of assets/icon.svg, on a grid 32 high.
    private static let shards: [[CGPoint]] = [
        [.init(x: 0, y: 14), .init(x: 8, y: 4), .init(x: 8, y: 22), .init(x: 0, y: 14)],
        [.init(x: 12, y: 10), .init(x: 19, y: 0), .init(x: 19, y: 22), .init(x: 12, y: 32)],
        [.init(x: 23, y: 9), .init(x: 31, y: 12), .init(x: 31, y: 17), .init(x: 23, y: 27)],
    ]

    func path(in rect: CGRect) -> Path {
        let scale = height / 32
        let t = min(1, max(0, opening))
        var whole = Path()
        for (index, shard) in Self.shards.enumerated() {
            let x = Self.bar / 2 + CGFloat(index) * Self.pitch
            let reach = (rect.height - Self.bar) * CGFloat(Self.firstLevels[index]) / 2
            let ends = [CGPoint(x: x, y: -reach), CGPoint(x: x, y: -reach), CGPoint(x: x, y: reach), CGPoint(x: x, y: reach)]
            let middle = (shard.map(\.y).max()! + shard.map(\.y).min()!) / 2 - 16
            let points = zip(shard, ends).map { point, end in
                let y = middle + (point.y - 16 - middle) * breath[index]
                return CGPoint(
                    x: rect.minX + point.x * scale * (1 - t) + end.x * t,
                    y: rect.midY + y * scale * (1 - t) + end.y * t)
            }
            var path = Path()
            path.addLines(points)
            path.closeSubpath()
            if t > 0 {
                path = path.union(path.strokedPath(
                    StrokeStyle(lineWidth: Self.bar * t, lineCap: .round, lineJoin: .round)))
            }
            whole.addPath(path)
        }
        return whole
    }

    /// The shards take turns, one round in 900 ms.
    static func breath(at time: TimeInterval) -> [CGFloat] {
        (0..<3).map { index in
            let phase = (time / 0.9 + 1 - Double(index) / 3).truncatingRemainder(dividingBy: 1)
            return phase < 1.0 / 3 ? 1 - 0.3 * sin(.pi * phase * 3) : 1
        }
    }
}
