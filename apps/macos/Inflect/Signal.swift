import AppKit

nonisolated struct CaptureSample: Codable {
    let levels: [Float]
    let audioMs: UInt32
    let latency: UInt32
    let text: String?
    let rawText: String?
    let source: AppContext?
}

/// The loudness of the last moments, one level for each bar of the waveform, the newest at the right.
struct Waveform {
    static let count = Int(DesignTokens.Bar.waveformCount)
    static let wordsCount = Int(DesignTokens.Bar.waveformWordsCount)

    private(set) var levels = [Float](repeating: 0, count: count)

    mutating func append(_ level: Float) {
        levels.removeFirst()
        levels.append(level)
    }

    static func width(_ count: Int) -> CGFloat {
        CGFloat(count - 1) * DesignTokens.Bar.waveformStep + DesignTokens.Bar.waveformStrokeMac
    }

    /// Speech is quiet beside the loudest sound a microphone can take.
    static func strength(_ level: Float) -> CGFloat { min(1, sqrt(max(0, CGFloat(level)) * 3)) }

    /// `at` is the middle of the left end. At `voice` 0 every bar is as short as in silence.
    static func draw(_ levels: [Float], count: Int, voice: CGFloat, at start: CGPoint, color: NSColor,
                     most: CGFloat = DesignTokens.Bar.waveformMax, in context: CGContext) {
        let least = DesignTokens.Bar.waveformMin
        let stroke = DesignTokens.Bar.waveformStrokeMac
        let newest = Array(levels.suffix(count))
        let path = CGMutablePath()
        for index in 0..<count {
            let heard = index - (count - newest.count)
            let level = heard < 0 ? 0 : strength(newest[heard])
            let height = least + (most - least) * level * voice
            path.addRoundedRect(in: CGRect(x: start.x + CGFloat(index) * DesignTokens.Bar.waveformStep, y: start.y - height / 2,
                                           width: stroke, height: height),
                                cornerWidth: stroke / 2, cornerHeight: stroke / 2)
        }
        context.setFillColor(color.cgColor)
        context.addPath(path)
        context.fillPath()
    }
}

enum Readout {
    static func clock(_ seconds: Int) -> String {
        String(format: "%d:%02d", seconds / 60, seconds % 60)
    }
    static func latency(_ milliseconds: UInt32) -> String {
        "\(milliseconds) ms"
    }
}
