// Generated from design/tokens.toml. Do not edit; edit design/tokens.toml and run `make tokens`.

import AppKit
import SwiftUI

enum DesignTokens {
    struct ColorPair {
        let light: Int
        let dark: Int
    }

    enum Colors {
        static let proofPlate = ColorPair(light: 0xD9DBDF, dark: 0xD9DBDF)
        static let iconPlate = ColorPair(light: 0xE6E6E8, dark: 0xE6E6E8)
        static let signaturePlate = ColorPair(light: 0x242426, dark: 0x242426)
        static let canvas = ColorPair(light: 0xFAF9F6, dark: 0x292826)
        static let rail = ColorPair(light: 0xF1F0EC, dark: 0x232220)
        static let panel = ColorPair(light: 0xF2F1ED, dark: 0x32312F)
        static let inset = ColorPair(light: 0xEFEDE9, dark: 0x363532)
        static let hover = ColorPair(light: 0xEAE8E3, dark: 0x3A3936)
        static let pressed = ColorPair(light: 0xDFDDD7, dark: 0x474543)
        static let desktop = ColorPair(light: 0xE4E2DD, dark: 0x393735)
        static let selection = ColorPair(light: 0xE5E3DD, dark: 0x41403D)
        static let text = ColorPair(light: 0x262521, dark: 0xF5F3EF)
        static let secondary = ColorPair(light: 0x44423E, dark: 0xDFDCD6)
        static let muted = ColorPair(light: 0x5F5B55, dark: 0xBFBAB2)
        static let controlEdge = ColorPair(light: 0x76736C, dark: 0xA6A099)
        static let divider = ColorPair(light: 0xE6E4DE, dark: 0x403F3C)
        static let focus = ColorPair(light: 0x34322D, dark: 0xEEECE6)
        static let accent = ColorPair(light: 0x625387, dark: 0xBEB1DB)
        static let onAccent = ColorPair(light: 0xFCFAFF, dark: 0x272237)
        static let danger = ColorPair(light: 0x913D40, dark: 0xF0B0A9)
        static let actionHover = ColorPair(light: 0x574878, dark: 0xCDC1E7)
        static let actionPressed = ColorPair(light: 0x483A68, dark: 0xAD9DCD)
        static let close = ColorPair(light: 0xFF5F57, dark: 0xFF5F57)
        static let minimize = ColorPair(light: 0xFEBC2E, dark: 0xFEBC2E)
        static let zoom = ColorPair(light: 0x28C840, dark: 0x28C840)
        static let barEdge = ColorPair(light: 0xD6D4CE, dark: 0x494744)
        static let barStop = ColorPair(light: 0xD6CBED, dark: 0xBEB1DB)
        static let barOnStop = ColorPair(light: 0x413454, dark: 0x272237)
        static let barShadow = ColorPair(light: 0x1B1712, dark: 0x1B1712)
    }

    enum Space {
        static let hairline: CGFloat = 1
        static let optical: CGFloat = 2
        static let bar: CGFloat = 3
        static let unit: CGFloat = 4
        static let tight: CGFloat = 6
        static let small: CGFloat = 8
        static let inset: CGFloat = 10
        static let gap: CGFloat = 12
        static let row: CGFloat = 16
        static let menu: CGFloat = 20
        static let section: CGFloat = 24
        static let large: CGFloat = 28
        static let page: CGFloat = 32
        static let group: CGFloat = 36
        static let setup: CGFloat = 40
        static let block: CGFloat = 48
    }

    enum Radius {
        static let signal: CGFloat = 2
        static let badge: CGFloat = 5
        static let control: CGFloat = 7
        static let row: CGFloat = 8
        static let sample: CGFloat = 12
        static let menu: CGFloat = 14
        static let window: CGFloat = 14
        static let strip: CGFloat = 24
        static let barSurface: CGFloat = 11
        static let barSurfaceInner: CGFloat = 10
        static let barKeycapInner: CGFloat = 4
    }

    enum TypeSize {
        static let small: CGFloat = 12
        static let control: CGFloat = 13
        static let label: CGFloat = 14
        static let entry: CGFloat = 15
        static let intro: CGFloat = 16
        static let selected: CGFloat = 17
        static let prompt: CGFloat = 18
        static let section: CGFloat = 20
        static let blocker: CGFloat = 22
        static let brand: CGFloat = 24
        static let page: CGFloat = 26
    }

    enum TypeWeight {
        static let regular: Font.Weight = .regular
        static let medium: Font.Weight = .medium
        static let semibold: Font.Weight = .semibold
        static let bold: Font.Weight = .bold

        enum AppKit {
            static let regular: NSFont.Weight = .regular
            static let medium: NSFont.Weight = .medium
            static let semibold: NSFont.Weight = .semibold
            static let bold: NSFont.Weight = .bold
        }
    }

    enum DurationMs {
        static let change: Int = 180
        static let pointer: Int = 120
        static let progress: Int = 140
        static let popoverEnter: Int = 180
        static let popoverLeave: Int = 140
        static let barMorph: Int = 190
        static let barFeedback: Int = 120
        static let barLeave: Int = 150
        static let processingDelay: Int = 150
        static let confirmation: Int = 900
        static let hint: Int = 3000
        static let notice: Int = 4000
    }

    enum DurationSeconds {
        static let change: Double = 0.18
        static let pointer: Double = 0.12
        static let progress: Double = 0.14
        static let popoverEnter: Double = 0.18
        static let popoverLeave: Double = 0.14
        static let barMorph: Double = 0.19
        static let barFeedback: Double = 0.12
        static let barLeave: Double = 0.15
        static let processingDelay: Double = 0.15
        static let confirmation: Double = 0.9
        static let hint: Double = 3
        static let notice: Double = 4
    }

    enum Motion {
        static let pressedScale: Double = 0.97
        static let curveC1X: Double = 0.22
        static let curveC1Y: Double = 0.7
        static let curveC2X: Double = 0.26
        static let curveC2Y: Double = 1
        static let pointerC1X: Double = 0.23
        static let pointerC1Y: Double = 1
        static let pointerC2X: Double = 0.32
        static let pointerC2Y: Double = 1
    }

    enum Bar {
        static let width: CGFloat = 544
        static let height: CGFloat = 64
        static let compactWidth: CGFloat = 352
        static let compactHeight: CGFloat = 48
        static let windowsWidth: CGFloat = 320
        static let windowsHeight: CGFloat = 48
        static let windowsPad: CGFloat = 16
        static let control: CGFloat = 32
        static let stopGlyph: CGFloat = 12
        static let stopGlyphRadius: CGFloat = 2
        static let labelInset: CGFloat = 48
        static let recoveryWidth: CGFloat = 126
        static let waveformStep: CGFloat = 5
        static let waveformStrokeMac: CGFloat = 3
        static let waveformStrokeWindows: CGFloat = 2.6
    }

    enum Layout {
        static let statusItem: CGFloat = 32
        static let windowWidth: CGFloat = 960
        static let windowHeight: CGFloat = 664
        static let setupWidth: CGFloat = 680
        static let setupHeight: CGFloat = 564
        static let rail: CGFloat = 196
        static let compactRail: CGFloat = 60
        static let pageWidth: CGFloat = 700
        static let popover: CGFloat = 376
        static let correction: CGFloat = 414
        static let control: CGFloat = 30
        static let field: CGFloat = 36
        static let target: CGFloat = 28
        static let primary: CGFloat = 34
        static let key: CGFloat = 72
        static let keyHeight: CGFloat = 24
        static let badge: CGFloat = 22
        static let dot: CGFloat = 6
        static let search: CGFloat = 228
        static let header: CGFloat = 80
        static let empty: CGFloat = 350
        static let toggleWidth: CGFloat = 32
        static let toggleHeight: CGFloat = 18
        static let thumb: CGFloat = 12
        static let progress: CGFloat = 5
    }
}
