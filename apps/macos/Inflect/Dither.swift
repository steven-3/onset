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
