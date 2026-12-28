import AppKit

enum Contrast {
    static func report() throws {
        let surfaces = ["canvas": Ink.canvas, "rail": Ink.rail, "panel": Ink.panel, "inset": Ink.inset]
        let labels = ["text": Ink.text, "secondary": Ink.secondary, "muted": Ink.muted, "link": Ink.link,
                      "danger": Ink.danger, "warning": Ink.warning, "success": Ink.success]
        let main = ["action": Ink.color(GlassToken.action), "actionHover": Ink.color(GlassToken.actionHover),
                    "actionPressed": Ink.color(GlassToken.actionPressed)]
        let bar = ["action": Ink.action, "actionHover": Ink.actionHover, "actionPressed": Ink.actionPressed]
        let key = Type.key
        print("Shortcut face", key.fontName, key.familyName ?? "")
        // Draw the tint over an opaque sRGB pixel. NSColor.blended interpolates
        // in calibrated RGB and returns a different value than source-over.
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let sample = CGContext(data: nil, width: 1, height: 1, bitsPerComponent: 8,
                                     bytesPerRow: 4, space: space,
                                     bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
              let pixel = sample.data?.assumingMemoryBound(to: UInt8.self) else {
            throw CocoaError(.featureUnsupported)
        }
        @MainActor func over(_ pair: DesignTokens.ColorPair, _ base: NSColor) -> NSColor {
            for paint in [base, Ink.color(pair)] {
                sample.setFillColor(paint.cgColor)
                sample.fill(CGRect(x: 0, y: 0, width: 1, height: 1))
            }
            return NSColor(srgbRed: CGFloat(pixel[0]) / 255, green: CGFloat(pixel[1]) / 255,
                           blue: CGFloat(pixel[2]) / 255, alpha: 1)
        }
        for appearance in [NSAppearance.Name.darkAqua, .aqua] {
            guard let mode = NSAppearance(named: appearance) else { throw CocoaError(.featureUnsupported) }
            var failures: [String] = []
            mode.performAsCurrentDrawingAppearance {
                func luminance(_ color: NSColor) -> Double {
                    let rgb = color.usingColorSpace(.sRGB)!
                    func linear(_ component: Double) -> Double {
                        component <= 0.04045 ? component / 12.92 : pow((component + 0.055) / 1.055, 2.4)
                    }
                    return 0.2126 * linear(rgb.redComponent) + 0.7152 * linear(rgb.greenComponent) + 0.0722 * linear(rgb.blueComponent)
                }
                func check(_ name: String, _ fg: NSColor, _ bg: NSColor, _ minimum: Double) {
                    let a = luminance(fg), b = luminance(bg)
                    let ratio = (max(a,b) + 0.05) / (min(a,b) + 0.05)
                    print(appearance.rawValue, name, String(format: "%.3f", ratio), minimum)
                    if ratio < minimum { failures.append(name) }
                }
                for (base, bg) in surfaces.sorted(by: { $0.key < $1.key }) {
                    for (role, fg) in labels.sorted(by: { $0.key < $1.key }) { check("\(role)/\(base)", fg, bg, 4.5) }
                }
                // The brightest and darkest possible desktops bound the contrast of each tint.
                let desktop: NSColor = appearance == .darkAqua ? .white : .black
                let rail = over(GlassToken.sidebar, desktop)
                let selection = over(GlassToken.chosen, rail)
                check("navigation/glass", Ink.color(GlassToken.navigation), rail, 4.5)
                check("active/glass", Ink.text, selection, 4.5)
                check("symbol/glass", Ink.color(GlassToken.sidebarSymbol), selection, 3)
                let page = over(GlassToken.page, desktop)
                let popup = over(GlassToken.popover, desktop)
                for (role, fg) in labels.sorted(by: { $0.key < $1.key }) {
                    check("\(role)/page", fg, page, 4.5)
                    check("\(role)/card", fg, over(GlassToken.card, page), 4.5)
                    check("\(role)/menuCard", fg, over(GlassToken.card, popup), 4.5)
                }
                for (name, fill) in main.sorted(by: { $0.key < $1.key }) { check("onAction/\(name)", Ink.color(GlassToken.onAction), fill, 4.5) }
                for (name, fill) in bar.sorted(by: { $0.key < $1.key }) { check("bar/\(name)", Ink.onAction, fill, 4.5) }
                check("row/selection", Ink.text, Ink.selection, 4.5)
                check("chosen/segment", Ink.text, Ink.segment, 4.5)
                check("other/track", Ink.secondary, Ink.track, 4.5)
                check("switchOn/panel", Ink.accent, Ink.panel, 3)
                check("focus/canvas", Ink.focus, Ink.canvas, 3)
                check("focus/inset", Ink.focus, Ink.inset, 3)
            }
            if !failures.isEmpty { throw EngineFailure(message: failures.joined(separator: ", ")) }
        }
    }
}
