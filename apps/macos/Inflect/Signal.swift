import SwiftUI

nonisolated struct TakeSignal: Codable {
    let id: HistoryId
    let levels: [Float]
}

nonisolated struct CaptureSample: Codable {
    let levels: [Float]
    let audioMs: UInt32
    let latency: UInt32
    let text: String?
    let rawText: String?
    let source: AppContext?
}

struct Envelope {
    private var samples: [(time: TimeInterval, value: Float)] = []
    var levels: [Float] { samples.map(\.value) }

    mutating func append(_ value: Float, at time: TimeInterval) {
        samples.removeAll { time - $0.time > 1.2 }
        samples.append((time, value))
    }

    // Resample only captured RMS levels, keeping the bar spacing fixed as the buffer fills.
    static func draw(_ levels: [Float], in rect: CGRect, context: CGContext, color: CGColor) {
        guard !levels.isEmpty else { return }
        let spacing: CGFloat = 5
        let count = Int(rect.width / spacing)
        let start = rect.midX - CGFloat(count - 1) * spacing / 2
        context.saveGState()
        context.setStrokeColor(color)
        context.setLineCap(.round)
        context.setLineWidth(Space.bar)
        for index in 0..<count {
            let position = CGFloat(index) * CGFloat(levels.count - 1) / CGFloat(max(1, count - 1))
            let left = Int(position)
            let right = min(left + 1, levels.count - 1)
            let sample = CGFloat(levels[left]) + (position - CGFloat(left)) * CGFloat(levels[right] - levels[left])
            let height = max(0.1, min(1, sqrt(max(0, sample) * 3)) * (rect.height - Space.bar) / 2)
            let x = start + CGFloat(index) * spacing
            context.move(to: CGPoint(x: x, y: rect.midY - height))
            context.addLine(to: CGPoint(x: x, y: rect.midY + height))
        }
        context.strokePath()
        context.restoreGState()
    }
}

struct SignalTrace: View {
    @Environment(\.self) private var environment
    let levels: [Float]

    var body: some View {
        Canvas { canvas, size in
            let color = Onset.muted.resolve(in: environment).cgColor
            canvas.withCGContext {
                Envelope.draw(levels, in: CGRect(origin: .zero, size: size), context: $0, color: color)
            }
        }.accessibilityHidden(true)
    }
}

enum Readout {
    static func clock(_ seconds: Int) -> String {
        String(format: "%02d:%02d", seconds / 60, seconds % 60)
    }
    static func duration(_ milliseconds: UInt32) -> String {
        milliseconds > 0 ? clock(Int(milliseconds / 1000)) : "—"
    }
    static func latency(_ milliseconds: UInt32) -> String {
        "\(milliseconds) ms"
    }
}
