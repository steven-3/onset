// Generated from design/tokens.toml. Do not edit; edit design/tokens.toml and run `make tokens`.

import CoreGraphics

enum Tokens {
    struct ColorPair: Sendable {
        let light: Int
        let dark: Int
        var lightAlpha = 1.0
        var darkAlpha = 1.0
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
        static let key = ColorPair(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 0.8, darkAlpha: 0.164)
        static let keyPressed = ColorPair(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 1, darkAlpha: 0.34)
        static let barControl = ColorPair(light: 0x000000, dark: 0xFFFFFF, lightAlpha: 0.07, darkAlpha: 0.13)
        static let liveControl = ColorPair(light: 0xFCFAFF, dark: 0x272237, lightAlpha: 0.17, darkAlpha: 0.13)
        static let liveQuiet = ColorPair(light: 0xFCFAFF, dark: 0x272237, lightAlpha: 0.86, darkAlpha: 0.8)
        static let cardButton = ColorPair(light: 0xE1DFD9, dark: 0x454340)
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

    enum Size {
        static let keyWidth: CGFloat = 32.8
        static let keyHeight: CGFloat = 43
        static let keyGap: CGFloat = 6.7
        static let rowGap: CGFloat = 11
        static let keyMargin: CGFloat = 6.8
        static let keyRadius: CGFloat = 7
        static let compactHeight: CGFloat = 163
        static let fullHeight: CGFloat = 260
        static let barCompact: CGFloat = 48
        static let barFull: CGFloat = 42
        static let barTall: CGFloat = 76
        static let barControlCompact: CGFloat = 40
        static let barControlFull: CGFloat = 34
        static let undoGap: CGFloat = 8
        static let cardRadius: CGFloat = 26
        static let appBar: CGFloat = 62
        static let appMargin: CGFloat = 21
        static let stopGlyph: CGFloat = 14
        static let stopGlyphRadius: CGFloat = 4
    }

    enum Seconds {
        static let flood: Double = 0.38
        static let morphOpen: Double = 0.3
        static let morphClose: Double = 0.28
        static let drain: Double = 0.24
        static let split: Double = 0.4
        static let size: Double = 0.42
        static let confirmation: Double = 1.5
        static let undo: Double = 8
        static let holdThreshold: Double = 0.25
        static let slowStart: Double = 0.5
        static let noSpeech: Double = 8
        static let reduced: Double = 0.14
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
}
