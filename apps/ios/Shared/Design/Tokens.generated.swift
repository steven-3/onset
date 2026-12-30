// Generated from design/tokens.toml. Do not edit; edit design/tokens.toml and run `make tokens`.

import CoreGraphics

/// Not the main actor’s: SwiftUI also draws on a thread of its own.
nonisolated enum Tokens {
    struct ColorPair: Sendable {
        let light: Int
        let dark: Int
        var lightAlpha = 1.0
        var darkAlpha = 1.0
    }

    enum Colors {
        static let rail = ColorPair(light: 0xECEDEF, dark: 0x131416)
        static let canvas = ColorPair(light: 0xF8F8F9, dark: 0x1C1D20)
        static let panel = ColorPair(light: 0xFFFFFF, dark: 0x232529)
        static let inset = ColorPair(light: 0xFFFFFF, dark: 0x2D2F34)
        static let hover = ColorPair(light: 0xF1F2F4, dark: 0x34373D)
        static let pressed = ColorPair(light: 0xE4E6E9, dark: 0x3C4046)
        static let selection = ColorPair(light: 0xDCDEE2, dark: 0x2A2C30)
        static let track = ColorPair(light: 0xE9EBEE, dark: 0x17181A)
        static let segment = ColorPair(light: 0xFFFFFF, dark: 0x373A40)
        static let desktop = ColorPair(light: 0xD5D8DD, dark: 0x303236)
        static let text = ColorPair(light: 0x17181A, dark: 0xF4F5F6)
        static let secondary = ColorPair(light: 0x4A4E55, dark: 0xB4B7BD)
        static let muted = ColorPair(light: 0x62666E, dark: 0x9DA1A9)
        static let edge = ColorPair(light: 0xE0E1E4, dark: 0x37393D)
        static let divider = ColorPair(light: 0xECEDEF, dark: 0x323438)
        static let controlEdge = ColorPair(light: 0x7D818A, dark: 0x80848C)
        static let focus = ColorPair(light: 0x1F66D6, dark: 0x7DB0FF)
        static let action = ColorPair(light: 0x17181A, dark: 0xF4F5F6)
        static let onAction = ColorPair(light: 0xFFFFFF, dark: 0x17181A)
        static let actionHover = ColorPair(light: 0x2E3035, dark: 0xFFFFFF)
        static let actionPressed = ColorPair(light: 0x44474E, dark: 0xD5D8DC)
        static let accent = ColorPair(light: 0x2F7BEE, dark: 0x4A8DF6)
        static let onAccent = ColorPair(light: 0xFFFFFF, dark: 0xFFFFFF)
        static let link = ColorPair(light: 0x1F66D6, dark: 0x7DB0FF)
        static let toggleOff = ColorPair(light: 0xC6C9CF, dark: 0x43464D)
        static let blood = ColorPair(light: 0xB4121F, dark: 0xE22A42)
        static let bloodBright = ColorPair(light: 0xE5303B, dark: 0xFF5A5F)
        static let bloodDeep = ColorPair(light: 0x6E0A14, dark: 0x5A0A12)
        static let showEmber = ColorPair(light: 0xE8833A, dark: 0xE8833A)
        static let showEmberLow = ColorPair(light: 0xB3541E, dark: 0xB3541E)
        static let showEmberDeep = ColorPair(light: 0x6B2E10, dark: 0x6B2E10)
        static let showRoseLow = ColorPair(light: 0xA9564E, dark: 0xA9564E)
        static let showRoseDeep = ColorPair(light: 0x6B3A36, dark: 0x6B3A36)
        static let showThird = ColorPair(light: 0x8F2E3B, dark: 0x8F2E3B)
        static let showFourth = ColorPair(light: 0x6A6D74, dark: 0x6A6D74)
        static let recording = ColorPair(light: 0xE5372E, dark: 0xFF5A52)
        static let success = ColorPair(light: 0x19713F, dark: 0x6CC892)
        static let warning = ColorPair(light: 0x8A5A00, dark: 0xF0B95A)
        static let danger = ColorPair(light: 0xB3261E, dark: 0xFF938A)
        static let barSurface = ColorPair(light: 0x1B1C1F, dark: 0x1B1C1F)
        static let barEdge = ColorPair(light: 0x3A3B3E, dark: 0x3A3B3E)
        static let barText = ColorPair(light: 0xF4F5F6, dark: 0xF4F5F6)
        static let barMuted = ColorPair(light: 0xA5A8AE, dark: 0xA5A8AE)
        static let barControl = ColorPair(light: 0x323438, dark: 0x323438)
        static let barControlHover = ColorPair(light: 0x43464D, dark: 0x43464D)
        static let barRecording = ColorPair(light: 0xFF5A52, dark: 0xFF5A52)
        static let barSuccess = ColorPair(light: 0x6CC892, dark: 0x6CC892)
        static let barNotch = ColorPair(light: 0x000000, dark: 0x000000)
        static let barShadow = ColorPair(light: 0x000000, dark: 0x000000)
        static let barWarning = ColorPair(light: 0xF0B95A, dark: 0xF0B95A)
        static let buddyEvent = ColorPair(light: 0xFF9F91, dark: 0xFF9F91)
        static let buddyFlight = ColorPair(light: 0x83C7FA, dark: 0x83C7FA)
        static let buddyEvening = ColorPair(light: 0xBBC9F7, dark: 0xBBC9F7)
        static let buddyDue = ColorPair(light: 0xFFCB72, dark: 0xFFCB72)
        static let buddyAdded = ColorPair(light: 0x7ADABA, dark: 0x7ADABA)
        static let buddyWaiting = ColorPair(light: 0xFFB084, dark: 0xFFB084)
        static let buddyFailure = ColorPair(light: 0xFF909E, dark: 0xFF909E)
        static let buddyWaitingWord = ColorPair(light: 0xFFA04D, dark: 0xFFA04D)
        static let buddyFailureWord = ColorPair(light: 0xFF6B60, dark: 0xFF6B60)
        static let buddyShot = ColorPair(light: 0x8CDADA, dark: 0x8CDADA)
        static let buddySchedule = ColorPair(light: 0xFFB7A5, dark: 0xFFB7A5)
        static let buddyAnswer = ColorPair(light: 0x90B6FF, dark: 0x90B6FF)
        static let buddyHint = ColorPair(light: 0xE9D788, dark: 0xE9D788)
        static let key = ColorPair(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 0.95, darkAlpha: 0.164)
        static let keyPressed = ColorPair(light: 0x565656, dark: 0xF6F6F6, lightAlpha: 0.207, darkAlpha: 0.458)
        static let letterPressed = ColorPair(light: 0xE3E3E3, dark: 0xD9D9D9, lightAlpha: 0.76, darkAlpha: 0.4)
        static let keyPopover = ColorPair(light: 0xFFFFFF, dark: 0x565656, lightAlpha: 1, darkAlpha: 1)
        static let accentChosen = ColorPair(light: 0xE4E4E6, dark: 0x616164, lightAlpha: 1, darkAlpha: 1)
        static let returnMain = ColorPair(light: 0x007AFF, dark: 0x007AFF, lightAlpha: 1, darkAlpha: 1)
        static let returnOff = ColorPair(light: 0x565656, dark: 0xF6F6F6, lightAlpha: 0.24, darkAlpha: 0.416)
        static let symbolOff = ColorPair(light: 0x000000, dark: 0xFFFFFF, lightAlpha: 0.1, darkAlpha: 0.1)
        static let suggestion = ColorPair(light: 0x4A4A4C, dark: 0xA2A2A2, lightAlpha: 1, darkAlpha: 1)
        static let suggestionNext = ColorPair(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 0.6, darkAlpha: 0.37)
        static let swipeTrail = ColorPair(light: 0x999EA8, dark: 0x999EA8, lightAlpha: 0.4, darkAlpha: 0.5)
        static let tile = ColorPair(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 0.8, darkAlpha: 0.164)
        static let tileChosen = ColorPair(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 1, darkAlpha: 0.34)
        static let restControl = ColorPair(light: 0x000000, dark: 0xFFFFFF, lightAlpha: 0.07, darkAlpha: 0.13)
        static let swipeDelete = ColorPair(light: 0xB3261E, dark: 0xB3261E, lightAlpha: 1, darkAlpha: 1)
        static let swipeCopy = ColorPair(light: 0x62666E, dark: 0x62666E, lightAlpha: 1, darkAlpha: 1)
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
        static let card: CGFloat = 14
    }

    enum Radius {
        static let card: CGFloat = 12
        static let badge: CGFloat = 5
        static let control: CGFloat = 8
        static let row: CGFloat = 8
        static let sample: CGFloat = 12
        static let menu: CGFloat = 12
        static let window: CGFloat = 14
        static let strip: CGFloat = 24
        static let barSurface: CGFloat = 24
        static let barSurfaceInner: CGFloat = 23
        static let barKeycapInner: CGFloat = 4
    }

    enum Wave {
        static let waveformMin: CGFloat = 4
        static let waveformMax: CGFloat = 30
        static let waveformWordsCount: CGFloat = 5
        static let waveformStep: CGFloat = 6
        static let waveformStrokeMac: CGFloat = 3
        static let waveformStrokeWindows: CGFloat = 3
        static let waveformCount: CGFloat = 28
    }

    enum Size {
        static let keyHeight: CGFloat = 43
        static let keyGap: CGFloat = 6
        static let rowGap: CGFloat = 11
        static let keyMargin: CGFloat = 6.5
        static let keyRadius: CGFloat = 8
        static let keyMarginLandscape: CGFloat = 4
        static let popoverRadius: CGFloat = 13.5
        static let accentsRadius: CGFloat = 20
        static let accentRadius: CGFloat = 10
        static let compactHeight: CGFloat = 160
        static let fullHeight: CGFloat = 274
        static let barCompact: CGFloat = 48
        static let barFull: CGFloat = 42
        static let barTall: CGFloat = 76
        static let barControlCompact: CGFloat = 40
        static let barControlFull: CGFloat = 34
        static let undoGap: CGFloat = 8
        static let cardRadius: CGFloat = 26
        static let appBar: CGFloat = 62
        static let appMargin: CGFloat = 21
        static let appBarControl: CGFloat = 50
        static let touch: CGFloat = 44
        static let stopGlyph: CGFloat = 14
        static let stopGlyphRadius: CGFloat = 4
        static let recordingDot: CGFloat = 8
        static let barCross: CGFloat = 15
        static let appWave: CGFloat = 44
        static let settledWave: CGFloat = 105
        static let readableWidth: CGFloat = 600
        static let appBarWidth: CGFloat = 440
        static let appBarSymbol: CGFloat = 28
        static let setupRow: CGFloat = 52
        static let barLandscape: CGFloat = 36
        static let barControlLandscape: CGFloat = 30
        static let barTallLandscape: CGFloat = 60
        static let barText: CGFloat = 17
        static let barTextFull: CGFloat = 16
        static let barTextLandscape: CGFloat = 15
        static let barQuietText: CGFloat = 15
        static let barQuietTextLandscape: CGFloat = 14
        static let barSmallText: CGFloat = 13
        static let barChevron: CGFloat = 11
        static let barLead: CGFloat = 16
        static let barLeadFull: CGFloat = 14
        static let waveFull: CGFloat = 28
        static let waveLandscape: CGFloat = 22
        static let dictateCompact: CGFloat = 124
        static let dictateFull: CGFloat = 112
        static let dictateLandscape: CGFloat = 104
        static let dictateNarrow: CGFloat = 56
        static let undoCompact: CGFloat = 98
        static let undoFull: CGFloat = 90
        static let restoreCompact: CGFloat = 112
        static let restoreFull: CGFloat = 102
        static let suggestion: CGFloat = 68
        static let suggestionMode: CGFloat = 110
        static let emojiQuery: CGFloat = 124
        static let emoji: CGFloat = 32
        static let emojiCell: CGFloat = 46
        static let emojiGroup: CGFloat = 14
        static let emojiMark: CGFloat = 29
        static let keyboardWidth: CGFloat = 620
        static let trail: CGFloat = 20
        static let glanceMark: CGFloat = 16
        static let glanceClock: CGFloat = 40
        static let glanceCancel: CGFloat = 112
        static let glanceLine: CGFloat = 22
    }

    enum Seconds {
        static let change: Double = 0.18
        static let pointer: Double = 0.12
        static let processingDelay: Double = 0.15
        static let confirmation: Double = 0.9
        static let trail: Double = 0.36
        static let trailLeave: Double = 0.6
        static let grow: Double = 0.3
        static let undo: Double = 8
        static let holdThreshold: Double = 0.25
        static let slowStart: Double = 0.5
        static let noSpeech: Double = 8
        static let reduced: Double = 0.14
        static let undoSpoken: Double = 20
    }

    enum Motion {
        static let pressedScale: Double = 0.97
        static let disabledOpacity: Double = 0.46
        static let curveC1X: Double = 0.22
        static let curveC1Y: Double = 0.7
        static let curveC2X: Double = 0.26
        static let curveC2Y: Double = 1
        static let pointerC1X: Double = 0.23
        static let pointerC1Y: Double = 1
        static let pointerC2X: Double = 0.32
        static let pointerC2Y: Double = 1
        static let scrimOpacity: Double = 0.32
        static let pressedOpacity: Double = 0.82
    }
}
