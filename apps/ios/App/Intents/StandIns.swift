import SwiftUI

// Stand-ins for parts built elsewhere. Delete this file when the real ones are in Shared.

/// The Onset mark, 31 by 32.
nonisolated struct MarkShape: Shape {
    func path(in rect: CGRect) -> Path {
        let shards: [[CGPoint]] = [
            [.init(x: 0, y: 14), .init(x: 8, y: 4), .init(x: 8, y: 22)],
            [.init(x: 12, y: 10), .init(x: 19, y: 0), .init(x: 19, y: 22), .init(x: 12, y: 32)],
            [.init(x: 23, y: 9), .init(x: 31, y: 12), .init(x: 31, y: 17), .init(x: 23, y: 27)],
        ]
        let scale = min(rect.width / 31, rect.height / 32)
        var path = Path()
        for shard in shards {
            path.addLines(shard)
            path.closeSubpath()
        }
        return path.applying(CGAffineTransform(
            translationX: rect.midX - 15.5 * scale, y: rect.midY - 16 * scale).scaledBy(x: scale, y: scale))
    }
}

/// The last moments of sound, newest at the right.
struct WaveformView: View {
    var levels: [Float]
    var color: Color

    var body: some View {
        Canvas { context, size in
            let count = min(levels.count, Int(size.width / 5))
            for (index, level) in levels.suffix(count).enumerated() {
                let height = 3 + (size.height - 3) * CGFloat(min(1, level))
                let bar = CGRect(
                    x: size.width - CGFloat(count - index) * 5, y: (size.height - height) / 2, width: 3, height: height)
                context.fill(Path(roundedRect: bar, cornerRadius: 1.5), with: .color(color))
            }
        }
    }
}
