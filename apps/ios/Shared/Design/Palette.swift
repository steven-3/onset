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

/// Onset’s colours by what they are for. The rules are in design/DESIGN.md.
enum Palette {
    // From back to front.
    static let canvas = Tokens.Colors.canvas.color
    static let panel = Tokens.Colors.panel.color
    static let inset = Tokens.Colors.inset.color
    static let selection = Tokens.Colors.selection.color
    static let track = Tokens.Colors.track.color
    static let edge = Tokens.Colors.edge.color
    static let divider = Tokens.Colors.divider.color

    static let text = Tokens.Colors.text.color
    static let secondary = Tokens.Colors.secondary.color
    static let muted = Tokens.Colors.muted.color

    /// The main button of a view, and Dictate. At most one in a view.
    static let action = Tokens.Colors.action.color
    static let onAction = Tokens.Colors.onAction.color
    /// A switch that is on, and progress. Nothing else.
    static let accent = Tokens.Colors.accent.color
    static let link = Tokens.Colors.link.color

    // Always with a word or a symbol.
    static let success = Tokens.Colors.success.color
    static let warning = Tokens.Colors.warning.color
    static let danger = Tokens.Colors.danger.color

    static let swipeDelete = Tokens.Colors.swipeDelete.color
    static let swipeCopy = Tokens.Colors.swipeCopy.color

    // The recording bar, the same in light and dark.
    static let barSurface = Tokens.Colors.barSurface.color
    static let barEdge = Tokens.Colors.barEdge.color
    static let barText = Tokens.Colors.barText.color
    static let barMuted = Tokens.Colors.barMuted.color
    static let barControl = Tokens.Colors.barControl.color
    static let barRecording = Tokens.Colors.barRecording.color
    static let barSuccess = Tokens.Colors.barSuccess.color
    static let barWarning = Tokens.Colors.barWarning.color

    // The keyboard, over what iOS draws behind it.
    static let key = Tokens.Colors.key.color
    static let tile = Tokens.Colors.tile.color
    static let tileChosen = Tokens.Colors.tileChosen.color
    static let suggestion = Tokens.Colors.suggestion.color
    static let suggestionNext = Tokens.Colors.suggestionNext.color
    static let restControl = Tokens.Colors.restControl.color
}
