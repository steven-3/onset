// Generated from design/tokens.toml. Do not edit; edit design/tokens.toml and run `make tokens`.

import AppKit
import SwiftUI

enum DesignTokens {
    struct ColorPair {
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
        static let close = ColorPair(light: 0xFF5F57, dark: 0xFF5F57)
        static let minimize = ColorPair(light: 0xFEBC2E, dark: 0xFEBC2E)
        static let zoom = ColorPair(light: 0x28C840, dark: 0x28C840)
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
        static let lineControl: CGFloat = 18
        static let lineLabel: CGFloat = 20
        static let lineEntry: CGFloat = 22
        static let linePage: CGFloat = 32
        static let trackingPage: CGFloat = -0.015
        static let lineSection: CGFloat = 26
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
        static let notPasted: Int = 8000
        static let helperWaiting: Int = 12000
        static let helperNews: Int = 5000
        static let helperAnswer: Int = 6000
        static let helperAnswerWord: Int = 280
        static let helperShow: Int = 6000
        static let buddyTurn: Int = 300
        static let buddyGlance: Int = 480
        static let buddyRestMin: Int = 60000
        static let buddyRestMax: Int = 120000
        static let buddyIdleLimit: Int = 120000
        static let buddyPulse: Int = 1500
        static let buddyFrame: Int = 33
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
        static let notPasted: Double = 8
        static let helperWaiting: Double = 12
        static let helperNews: Double = 5
        static let helperAnswer: Double = 6
        static let helperAnswerWord: Double = 0.28
        static let helperShow: Double = 6
        static let buddyTurn: Double = 0.3
        static let buddyGlance: Double = 0.48
        static let buddyRestMin: Double = 60
        static let buddyRestMax: Double = 120
        static let buddyIdleLimit: Double = 120
        static let buddyPulse: Double = 1.5
        static let buddyFrame: Double = 0.033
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

    enum Bar {
        static let waveformMin: CGFloat = 4
        static let waveformMax: CGFloat = 30
        static let waveformWordsCount: CGFloat = 5
        static let width: CGFloat = 544
        static let height: CGFloat = 64
        static let compactWidth: CGFloat = 352
        static let compactHeight: CGFloat = 48
        static let windowsWidth: CGFloat = 480
        static let windowsHeight: CGFloat = 48
        static let windowsPad: CGFloat = 24
        static let control: CGFloat = 32
        static let stopGlyph: CGFloat = 12
        static let stopGlyphRadius: CGFloat = 2
        static let recoveryWidth: CGFloat = 126
        static let waveformStep: CGFloat = 6
        static let waveformStrokeMac: CGFloat = 3
        static let waveformStrokeWindows: CGFloat = 3
        static let waveformCount: CGFloat = 28
        static let inset: CGFloat = 18
        static let gap: CGFloat = 14
        static let dot: CGFloat = 8
        static let symbol: CGFloat = 16
        static let symbolStroke: CGFloat = 1.75
        static let notchEar: CGFloat = 58
        static let notchFlare: CGFloat = 8
        static let notchRadius: CGFloat = 12
        static let notchRadiusOpen: CGFloat = 22
        static let notchInset: CGFloat = 19
        static let notchLine: CGFloat = 34
        static let notchLines: CGFloat = 56
        static let notchButton: CGFloat = 26
        static let notchStop: CGFloat = 22
        static let notchStopGlyph: CGFloat = 8
        static let notchWave: CGFloat = 20
        static let notchWide: CGFloat = 420
        static let buddyWidth: CGFloat = 30
        static let buddyMenuWidth: CGFloat = 18
        static let buddyCompact: CGFloat = 18
        static let buddyHeader: CGFloat = 44
        static let buddyCompactHeader: CGFloat = 34
        static let buddyWing: CGFloat = 136
        static let buddyInset: CGFloat = 16
        static let buddyRadius: CGFloat = 22
        static let buddySymbol: CGFloat = 56
        static let buddySource: CGFloat = 18
        static let buddyRowSource: CGFloat = 14
        static let buddyField: CGFloat = 40
        static let buddyGlyph: CGFloat = 15
        static let buddyDot: CGFloat = 3
        static let buddyGlow: CGFloat = 36
        static let buddyGrid: CGFloat = 48
        static let alertWidth: CGFloat = 528
        static let alertWide: CGFloat = 600
        static let alertRow: CGFloat = 18
        static let alertButton: CGFloat = 28
        static let alertWhenGap: CGFloat = 12
        static let alertPad: CGFloat = 14
        static let showLine: CGFloat = 20
        static let showDay: CGFloat = 72
        static let showToday: CGFloat = 20
        static let showHill: CGFloat = 56
        static let showSky: CGFloat = 34
        static let showDegrees: CGFloat = 36
        static let showBar: CGFloat = 6
        static let showPicture: CGFloat = 236
        static let showPictures: CGFloat = 120
        static let showPictureMin: CGFloat = 96
        static let showMap: CGFloat = 184
        static let showDrop: CGFloat = 30
        static let showRow: CGFloat = 28
        static let showRule: CGFloat = 2
        static let showEvent: CGFloat = 6
        static let showRing: CGFloat = 72
        static let showPie: CGFloat = 96
        static let showStroke: CGFloat = 8
        static let showChart: CGFloat = 96
        static let showColumn: CGFloat = 24
        static let showCell: CGFloat = 14
        static let showHabit: CGFloat = 20
        static let showDate: CGFloat = 26
        static let showHour: CGFloat = 24
        static let showHours: CGFloat = 288
        static let showTag: CGFloat = 22
        static let showLeast: CGFloat = 132
        static let showMost: CGFloat = 620
        static let shadowDrop: CGFloat = 6
        static let shadowBlur: CGFloat = 18
        static let shadowAlpha: CGFloat = 0.32
    }

    enum Layout {
        static let pageMargin: CGFloat = 36
        static let navRow: CGFloat = 34
        static let appIcon: CGFloat = 32
        static let appIconSmall: CGFloat = 24
        static let settingRow: CGFloat = 50
        static let settingRowHelp: CGFloat = 62
        static let statusItem: CGFloat = 32
        static let windowWidth: CGFloat = 1040
        static let windowHeight: CGFloat = 700
        static let setupWidth: CGFloat = 680
        static let setupHeight: CGFloat = 564
        static let rail: CGFloat = 212
        static let pageWidth: CGFloat = 752
        static let popover: CGFloat = 376
        static let correction: CGFloat = 414
        static let control: CGFloat = 30
        static let field: CGFloat = 34
        static let target: CGFloat = 28
        static let keyHeight: CGFloat = 24
        static let badge: CGFloat = 22
        static let dot: CGFloat = 7
        static let waitingDot: CGFloat = 5
        static let search: CGFloat = 230
        static let header: CGFloat = 78
        static let empty: CGFloat = 350
        static let toggleWidth: CGFloat = 38
        static let toggleHeight: CGFloat = 22
        static let thumb: CGFloat = 18
        static let progress: CGFloat = 5
        static let icon: CGFloat = 16
        static let windowMinWidth: CGFloat = 760
        static let windowMinHeight: CGFloat = 480
        static let compactRailMac: CGFloat = 96
        static let sheet: CGFloat = 480
        static let sheetList: CGFloat = 400
        static let textArea: CGFloat = 112
    }

    enum MacGlass {
        static let page = ColorPair(light: 0xFBF8F5, dark: 0x0C0A0B, lightAlpha: 0.95, darkAlpha: 0.95)
        static let sidebar = ColorPair(light: 0xF6F1ED, dark: 0x130F10, lightAlpha: 0.8, darkAlpha: 0.8)
        static let popover = ColorPair(light: 0xFBF8F5, dark: 0x0E0B0C, lightAlpha: 0.9, darkAlpha: 0.88)
        static let card = ColorPair(light: 0xFFFFFF, dark: 0xFFF1EF, lightAlpha: 0.72, darkAlpha: 0.055)
        static let rim = ColorPair(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 0.84, darkAlpha: 0.13)
        static let rule = ColorPair(light: 0x17181A, dark: 0xFFFFFF, lightAlpha: 0.085, darkAlpha: 0.095)
        static let button = ColorPair(light: 0x17181A, dark: 0xFFFFFF, lightAlpha: 0.065, darkAlpha: 0.095)
        static let highlight = ColorPair(light: 0x17181A, dark: 0xFFFFFF, lightAlpha: 0.1, darkAlpha: 0.085)
        static let press = ColorPair(light: 0x17181A, dark: 0xFFFFFF, lightAlpha: 0.15, darkAlpha: 0.2)
        static let groove = ColorPair(light: 0x17181A, dark: 0x000000, lightAlpha: 0.065, darkAlpha: 0.22)
        static let detail = ColorPair(light: 0x515359, dark: 0xAFB2B9)
        static let navigation = ColorPair(light: 0x303236, dark: 0xE5E7E9)
        static let inset: CGFloat = 9
        static let sidebarRadius: CGFloat = 17
        static let windowRadius: CGFloat = 26
        static let cardRadius: CGFloat = 16
        static let rowRadius: CGFloat = 11
        static let line: CGFloat = 0.75
        static let heading: CGFloat = 28
        static let headerHeight: CGFloat = 84
        static let windowHeight: CGFloat = 720
        static let link = ColorPair(light: 0xA40F21, dark: 0xFF9BA0)
        static let historyIcon: CGFloat = 34
        static let proofMargin: CGFloat = 40
        static let moonHeight: CGFloat = 152
        static let moonGlow: CGFloat = 34
        static let moonEmpty: CGFloat = 88
        static let moonLogo: CGFloat = 124
        static let cornerWidth: CGFloat = 340
        static let cornerHeight: CGFloat = 84
        static let moonShade = ColorPair(light: 0xF0A3A9, dark: 0x5A0A18)
        static let moon = ColorPair(light: 0xDC1F3A, dark: 0xDC1F3A)
        static let action = ColorPair(light: 0xC81A33, dark: 0xD21D37)
        static let actionHover = ColorPair(light: 0xB4152C, dark: 0xBE182F)
        static let actionPressed = ColorPair(light: 0x971024, dark: 0x9E1226)
        static let onAction = ColorPair(light: 0xFFFFFF, dark: 0xFFFFFF)
        static let chosen = ColorPair(light: 0xDC1F3A, dark: 0xDC1F3A, lightAlpha: 0.13, darkAlpha: 0.24)
        static let bar = ColorPair(light: 0x0D0A0B, dark: 0x0D0A0B)
        static let barEdge = ColorPair(light: 0x4A2329, dark: 0x4A2329)
        static let barControl = ColorPair(light: 0x2E2426, dark: 0x2E2426)
        static let barControlHover = ColorPair(light: 0x443538, dark: 0x443538)
        static let poolWidth: CGFloat = 76
        static let poolHeight: CGFloat = 64
        static let sidebarSymbol = ColorPair(light: 0xA40F21, dark: 0xFFB0B4)
        static let fullSettings: CGFloat = 1660
        static let fullBuddy: CGFloat = 1080
    }
}
