import AppKit
import SwiftUI

/// The blood dither: an ordered Bayer pattern in which every cell is either on or off.
/// It is drawn once into a bitmap with one pixel for each cell and scaled up without smoothing,
/// so a still picture costs nothing after the first frame.
enum Dither {
    /// Points across one cell. Whole numbers keep the cells sharp on every display.
    static let cell: CGFloat = 2

    /// The 8 by 8 Bayer matrix as thresholds between 0 and 1.
    private static let thresholds: [Double] = (0..<64).map { index in
        let x = index % 8, y = index / 8
        var value = 0
        for bit in 0..<3 {
            let across = (x >> bit) & 1, down = (y >> bit) & 1
            value |= ((across ^ down) << 1 | down) << (2 * (2 - bit))
        }
        return (Double(value) + 0.5) / 64
    }

    /// `tone` answers for a cell, column first and row from the top. 0 leaves it clear, 1 gives the
    /// last ink, and what lies between is mixed from the two inks beside it.
    static func image(columns: Int, rows: Int, inks: [CGColor], tone: (Int, Int) -> Double) -> CGImage? {
        guard columns > 0, rows > 0, !inks.isEmpty,
              let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        let palette = [UInt32(0)] + inks.map { packed($0, in: space) }
        var pixels = [UInt32](repeating: 0, count: columns * rows)
        for row in 0..<rows {
            for column in 0..<columns {
                let level = min(max(tone(column, row), 0), 1) * Double(palette.count - 1)
                let below = min(Int(level), palette.count - 1)
                let above = min(below + 1, palette.count - 1)
                let on = level - Double(below) > thresholds[(row & 7) * 8 + (column & 7)]
                pixels[row * columns + column] = palette[on ? above : below]
            }
        }
        let info = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
        return pixels.withUnsafeMutableBytes { bytes in
            CGContext(data: bytes.baseAddress, width: columns, height: rows, bitsPerComponent: 8,
                      bytesPerRow: columns * 4, space: space, bitmapInfo: info)?.makeImage()
        }
    }

    private static func packed(_ ink: CGColor, in space: CGColorSpace) -> UInt32 {
        guard let color = ink.converted(to: space, intent: .defaultIntent, options: nil),
              let parts = color.components, parts.count == 4 else { return 0 }
        let alpha = parts[3]
        let bytes = [parts[0] * alpha, parts[1] * alpha, parts[2] * alpha, alpha]
            .map { UInt32((min(max($0, 0), 1) * 255).rounded()) }
        return (bytes[0] << 24 | bytes[1] << 16 | bytes[2] << 8 | bytes[3]).bigEndian
    }

    /// How deep red a point of a lit ball is, from the middle (0, 0) to the rim at distance 1.
    /// The light comes from the upper left. Nil outside the ball.
    static func ball(x: Double, y: Double) -> Double? {
        let distance = x * x + y * y
        guard distance <= 1 else { return nil }
        let light = (-0.45 * x - 0.6 * y + 0.66 * (1 - distance).squareRoot())
        return 0.5 + 0.5 * min(max(light, 0), 1)
    }
}

/// Red dots that rise from the bottom edge and thin out. Decoration: never under running text.
struct BloodRise: View {
    /// How much of the bottom row is filled.
    var strength = 0.4
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        if contrast == .standard {
            Canvas { context, size in
                let columns = Int((size.width / Dither.cell).rounded(.up))
                let rows = Int((size.height / Dither.cell).rounded(.up))
                let dark = scheme == .dark
                let inks = [DesignTokens.Colors.bloodDeep, DesignTokens.Colors.blood].map { pair in
                    let hex = dark ? pair.dark : pair.light
                    return CGColor(srgbRed: CGFloat(hex >> 16 & 0xFF) / 255, green: CGFloat(hex >> 8 & 0xFF) / 255,
                                   blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
                }
                guard let image = Dither.image(columns: columns, rows: rows, inks: inks, tone: { column, row in
                    let height = Double(row + 1) / Double(rows)
                    // A slow wave keeps the upper edge from being a ruler line.
                    let wave = 0.10 * sin(Double(column) / Double(max(columns, 1)) * 2 * .pi)
                    return strength * pow(max(height + wave * height, 0), 2.4)
                }) else { return }
                context.draw(
                    Image(decorative: image, scale: 1).interpolation(.none),
                    in: CGRect(x: 0, y: size.height - CGFloat(rows) * Dither.cell,
                               width: CGFloat(columns) * Dither.cell, height: CGFloat(rows) * Dither.cell))
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}

extension Dither {
    /// The craters of the moon: middle and radius, in parts of the moon's own radius.
    private static let craters: [(x: Double, y: Double, radius: Double)] = [
        (-0.38, -0.52, 0.17), (0.12, -0.70, 0.10), (-0.05, -0.30, 0.13), (0.42, -0.42, 0.20),
        (-0.62, -0.12, 0.12), (0.02, 0.10, 0.22), (0.55, 0.05, 0.10), (-0.35, 0.28, 0.15),
        (0.30, 0.45, 0.16), (-0.12, -0.86, 0.06), (0.66, -0.62, 0.07), (-0.70, -0.48, 0.07),
    ]

    /// How red a point of the moon is. The light comes from the upper left. Nil beside the moon.
    static func moon(x: Double, y: Double) -> Double? {
        let distance = x * x + y * y
        guard distance <= 1 else { return nil }
        let light = -0.42 * x - 0.62 * y + 0.66 * (1 - distance).squareRoot()
        var tone = 0.12 + 0.86 * min(max(light, 0), 1)
        for crater in craters {
            let across = (x - crater.x) / crater.radius, down = (y - crater.y) / crater.radius
            let reach = (across * across + down * down).squareRoot()
            if reach < 1 {
                // The wall on the side of the light lies in shade, the wall across from it is lit.
                tone += 0.20 * (across + down) * reach - 0.24 * (1 - reach * reach)
            }
        }
        return min(max(tone, 0), 1)
    }
}

/// Red dots in the shape of a moon or of light at an edge. Drawn once and still.
struct BloodDots: View {
    enum Shape {
        /// The whole moon.
        case full
        /// The upper part of a moon that is wider than the view, with a glow over it.
        case horizon
        /// From the top right corner towards the lower left.
        case corner
        /// From the right edge towards the middle.
        case edge
    }
    let shape: Shape
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        if contrast == .standard {
            Canvas { context, size in
                let columns = Int((size.width / Dither.cell).rounded(.up))
                let rows = Int((size.height / Dither.cell).rounded(.up))
                let inks = [GlassToken.moonShade, GlassToken.moon].map { pair in
                    let hex = scheme == .dark ? pair.dark : pair.light
                    return CGColor(srgbRed: CGFloat(hex >> 16 & 0xFF) / 255, green: CGFloat(hex >> 8 & 0xFF) / 255,
                                   blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
                }
                let width = Double(columns), height = Double(rows)
                guard let image = Dither.image(columns: columns, rows: rows, inks: inks, tone: { column, row in
                    tone(x: Double(column) + 0.5, y: Double(row) + 0.5, width: width, height: height)
                }) else { return }
                context.draw(Image(decorative: image, scale: 1).interpolation(.none),
                             in: CGRect(x: 0, y: 0, width: CGFloat(columns) * Dither.cell, height: CGFloat(rows) * Dither.cell))
            }.allowsHitTesting(false).accessibilityHidden(true)
        }
    }

    private func tone(x: Double, y: Double, width: Double, height: Double) -> Double {
        switch shape {
        case .full:
            return Dither.moon(x: 2 * x / width - 1, y: 2 * y / height - 1) ?? 0
        case .horizon:
            // The narrow sidebar shows a slice of the same moon, not a smaller one.
            let radius = max(0.6 * width, 0.85 * height)
            let across = (x - width / 2) / radius
            let down = (y - Double(GlassToken.moonGlow / Dither.cell)) / radius - 1
            let away = (across * across + down * down).squareRoot() - 1
            return Dither.moon(x: across, y: down) ?? 0.2 * exp(-9 * away)
        case .corner:
            let across = 1 - x / width, down = y / height
            return 0.5 * pow(max(1 - (across * across + down * down).squareRoot(), 0), 1.6)
        case .edge:
            return 0.55 * pow(x / width, 5)
        }
    }
}

/// Blood behind the waveform that rises with the voice. At rest it is a thin layer at the bottom.
@MainActor enum BloodPool {
    private static let steps = 24
    /// One picture for each height, made when it is first needed.
    private static var pictures: [Edge: [Int: CGImage]] = [:]

    enum Edge: Hashable {
        case bottom
        /// The left side, no higher than this.
        case side(CGFloat)
    }

    /// `at` is the middle of the edge it comes from. At `voice` 0 it has run dry.
    static func draw(_ levels: [Float], voice: CGFloat, at start: CGPoint, from edge: Edge = .bottom, in context: CGContext) {
        guard voice > 0, !NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast else { return }
        // Slower than the bars, which show each sound.
        let heard = levels.suffix(12)
        let loud = heard.isEmpty ? 0 : heard.reduce(0) { $0 + Waveform.strength($1) } / CGFloat(heard.count)
        let still = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        guard let picture = picture(Int(((still ? 0.4 : loud) * CGFloat(steps)).rounded()), edge) else { return }
        context.saveGState()
        context.interpolationQuality = .none
        context.setAlpha(voice)
        let size = CGSize(width: CGFloat(picture.width) * Dither.cell, height: CGFloat(picture.height) * Dither.cell)
        let corner = edge == .bottom ? CGPoint(x: start.x - size.width / 2, y: start.y) : CGPoint(x: start.x, y: start.y - size.height / 2)
        context.draw(picture, in: CGRect(origin: CGPoint(x: corner.x.rounded(), y: corner.y.rounded()), size: size))
        context.restoreGState()
    }

    private static func picture(_ step: Int, _ edge: Edge) -> CGImage? {
        if let made = pictures[edge]?[step] { return made }
        let long = Int(GlassToken.poolHeight / Dither.cell)
        let columns, rows: Int
        switch edge {
        case .bottom: (columns, rows) = (Int(GlassToken.poolWidth / Dither.cell), long)
        case .side(let height): (columns, rows) = (long, Int(height / Dither.cell))
        }
        let surface = 11 + 17 * Double(step) / Double(steps)
        let made = Dither.image(columns: columns, rows: rows, inks: [Ink.bloodDeep.cgColor, Ink.blood.cgColor]) { x, y in
            let side = edge != .bottom
            let across = side ? 2 * (Double(y) + 0.5) / Double(rows) - 1 : 2 * (Double(x) + 0.5) / Double(columns) - 1
            let depth = surface * (1 - 0.55 * across * across) - (side ? Double(x) + 0.5 : Double(rows - y) - 0.5)
            return min(max(depth / 17, 0), 0.92) * (1 - pow(abs(across), 3))
        }
        pictures[edge, default: [:]][step] = made
        return made
    }
}
