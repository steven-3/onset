import SwiftUI

/// Onset’s logo, for where the app has to say who it is: the Island and the Lock Screen.
nonisolated struct LogoShape: Shape {
    static let aspect: CGFloat = 31.0 / 32

    /// The points of assets/icon.svg, on a grid 32 high.
    private static let shards: [[CGPoint]] = [
        [.init(x: 0, y: 14), .init(x: 8, y: 4), .init(x: 8, y: 22)],
        [.init(x: 12, y: 10), .init(x: 19, y: 0), .init(x: 19, y: 22), .init(x: 12, y: 32)],
        [.init(x: 23, y: 9), .init(x: 31, y: 12), .init(x: 31, y: 17), .init(x: 23, y: 27)],
    ]

    func path(in rect: CGRect) -> Path {
        let scale = rect.height / 32
        return Path { path in
            for shard in Self.shards {
                path.addLines(shard.map { CGPoint(x: rect.minX + $0.x * scale, y: rect.minY + $0.y * scale) })
                path.closeSubpath()
            }
        }
    }
}
