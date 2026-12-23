import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

extension Tokens.ColorPair {
    var color: Color {
        #if canImport(UIKit)
        Color(uiColor: uiColor)
        #else
        Color(nsColor: NSColor(name: nil) { @Sendable appearance in
            let isDark = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            let (hex, alpha) = isDark ? (dark, darkAlpha) : (light, lightAlpha)
            return NSColor(srgbRed: Self.part(hex, 16), green: Self.part(hex, 8), blue: Self.part(hex, 0), alpha: alpha)
        })
        #endif
    }

    #if canImport(UIKit)
    var uiColor: UIColor {
        let pair = self
        // SwiftUI also asks for colours on its drawing thread.
        return UIColor { @Sendable traits in
            let isDark = traits.userInterfaceStyle == .dark
            let (hex, alpha) = isDark ? (pair.dark, pair.darkAlpha) : (pair.light, pair.lightAlpha)
            return UIColor(red: Self.part(hex, 16), green: Self.part(hex, 8), blue: Self.part(hex, 0), alpha: alpha)
        }
    }
    #endif

    nonisolated private static func part(_ hex: Int, _ shift: Int) -> CGFloat {
        CGFloat((hex >> shift) & 0xFF) / 255
    }
}

/// Onset’s colours by name.
enum Palette {
    static let canvas = Tokens.Colors.canvas.color
    static let panel = Tokens.Colors.panel.color
    static let inset = Tokens.Colors.inset.color
    static let selection = Tokens.Colors.selection.color
    static let text = Tokens.Colors.text.color
    static let secondary = Tokens.Colors.secondary.color
    static let muted = Tokens.Colors.muted.color
    static let divider = Tokens.Colors.divider.color
    static let controlEdge = Tokens.Colors.controlEdge.color
    static let accent = Tokens.Colors.accent.color
    static let onAccent = Tokens.Colors.onAccent.color
    static let danger = Tokens.Colors.danger.color
    static let key = Tokens.Colors.key.color
    static let keyPressed = Tokens.Colors.keyPressed.color
    static let restControl = Tokens.Colors.restControl.color
    static let liveControl = Tokens.Colors.liveControl.color
    static let liveQuiet = Tokens.Colors.liveQuiet.color
    static let cardButton = Tokens.Colors.cardButton.color
}
