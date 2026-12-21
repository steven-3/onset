import AppKit

enum Contrast {
    static func report() throws {
        let surfaces = ["canvas": Ink.canvas, "rail": Ink.rail, "panel": Ink.panel, "inset": Ink.inset,
                        "hover": Ink.hover, "pressed": Ink.pressed, "selection": Ink.selection,
                        "desktop": Ink.desktop, "divider": Ink.divider]
        let labels = ["text": Ink.text, "secondary": Ink.secondary, "muted": Ink.muted, "danger": Ink.danger,
                      "accent": Ink.accent, "controlEdge": Ink.controlEdge]
        let primary = ["accent": Ink.accent, "actionHover": Ink.actionHover, "actionPressed": Ink.actionPressed]
        let mono = Type.key
        print("Shortcut face", mono.fontName, mono.familyName ?? "")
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
                    for (role, fg) in labels.sorted(by: { $0.key < $1.key }) {
                        check("\(role)/\(base)", fg, bg, role == "controlEdge" ? 3 : 4.5)
                    }
                    for (role, fill) in primary.sorted(by: { $0.key < $1.key }) {
                        check("\(role)/\(base)", fill, bg, 3)
                    }
                }
                for (name, fill) in primary.sorted(by: { $0.key < $1.key }) {
                    check("onAccent/\(name)", Ink.onAccent, fill, 4.5)
                }
                check("segment", Ink.text, Ink.selection, 4.5)
                check("focus", Ink.focus, Ink.canvas, 3)
                check("fieldFocus", Ink.focus, Ink.inset, 3)
                check("offThumb", Ink.canvas, Ink.controlEdge, 3)
                check("onThumb", Ink.canvas, Ink.secondary, 3)
            }
            if !failures.isEmpty { throw EngineFailure(message: failures.joined(separator: ", ")) }
        }
    }
}
