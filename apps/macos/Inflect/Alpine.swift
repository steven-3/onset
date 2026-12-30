import SwiftUI

enum Ink {
    static let canvas = color(DesignTokens.Colors.canvas)
    static let rail = color(DesignTokens.Colors.rail)
    static let panel = color(DesignTokens.Colors.panel)
    static let inset = color(DesignTokens.Colors.inset)
    static let hover = color(DesignTokens.Colors.hover)
    static let pressed = color(DesignTokens.Colors.pressed)
    static let desktop = color(DesignTokens.Colors.desktop)
    static let selection = color(DesignTokens.Colors.selection)
    static let track = color(DesignTokens.Colors.track)
    static let segment = color(DesignTokens.Colors.segment)
    static let text = color(DesignTokens.Colors.text)
    static let secondary = color(DesignTokens.Colors.secondary)
    static let muted = color(GlassToken.detail)
    static let edge = color(DesignTokens.Colors.edge)
    static let divider = color(DesignTokens.Colors.divider)
    static let focus = color(GlassToken.link)
    static let action = color(DesignTokens.Colors.action)
    static let onAction = color(DesignTokens.Colors.onAction)
    static let actionHover = color(DesignTokens.Colors.actionHover)
    static let actionPressed = color(DesignTokens.Colors.actionPressed)
    static let accent = color(DesignTokens.Colors.blood)
    static let onAccent = color(DesignTokens.Colors.onAccent)
    static let link = color(GlassToken.link)
    static let toggleOff = color(DesignTokens.Colors.toggleOff)
    static let blood = color(DesignTokens.Colors.blood)
    static let bloodBright = color(DesignTokens.Colors.bloodBright)
    static let bloodDeep = color(DesignTokens.Colors.bloodDeep)
    static let showEmber = color(DesignTokens.Colors.showEmber)
    static let showEmberLow = color(DesignTokens.Colors.showEmberLow)
    static let showEmberDeep = color(DesignTokens.Colors.showEmberDeep)
    static let showRoseLow = color(DesignTokens.Colors.showRoseLow)
    static let showRoseDeep = color(DesignTokens.Colors.showRoseDeep)
    static let showThird = color(DesignTokens.Colors.showThird)
    static let showFourth = color(DesignTokens.Colors.showFourth)
    static let recording = color(DesignTokens.Colors.recording)
    static let success = color(DesignTokens.Colors.success)
    static let warning = color(DesignTokens.Colors.warning)
    static let danger = color(DesignTokens.Colors.danger)
    static let barSurface = color(GlassToken.bar)
    static let barEdge = color(GlassToken.barEdge)
    static let barText = color(DesignTokens.Colors.barText)
    static let barMuted = color(DesignTokens.Colors.barMuted)
    static let barControl = color(GlassToken.barControl)
    static let barControlHover = color(GlassToken.barControlHover)
    static let barRecording = color(DesignTokens.Colors.barRecording)
    static let barSuccess = color(DesignTokens.Colors.barSuccess)
    static let buddyEvent = color(DesignTokens.Colors.buddyEvent)
    static let buddyFlight = color(DesignTokens.Colors.buddyFlight)
    static let buddyEvening = color(DesignTokens.Colors.buddyEvening)
    static let buddyDue = color(DesignTokens.Colors.buddyDue)
    static let buddyAdded = color(DesignTokens.Colors.buddyAdded)
    static let buddyWaiting = color(DesignTokens.Colors.buddyWaiting)
    static let buddyFailure = color(DesignTokens.Colors.buddyFailure)
    static let buddyWaitingWord = color(DesignTokens.Colors.buddyWaitingWord)
    static let buddyFailureWord = color(DesignTokens.Colors.buddyFailureWord)
    static let buddyShot = color(DesignTokens.Colors.buddyShot)
    static let buddySchedule = color(DesignTokens.Colors.buddySchedule)
    static let buddyAnswer = color(DesignTokens.Colors.buddyAnswer)
    static let buddyHint = color(DesignTokens.Colors.buddyHint)
    static let barWarning = color(DesignTokens.Colors.barWarning)
    static let barNotch = color(DesignTokens.Colors.barNotch)
    static let barShadow = color(DesignTokens.Colors.barShadow)
    static let close = color(DesignTokens.Colors.close)
    static let minimize = color(DesignTokens.Colors.minimize)
    static let zoom = color(DesignTokens.Colors.zoom)

    static func color(_ pair: DesignTokens.ColorPair) -> NSColor {
        NSColor(name: nil) { appearance in
            let dark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            let hex = dark ? pair.dark : pair.light
            return NSColor(srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat(hex >> 8 & 255) / 255,
                           blue: CGFloat(hex & 255) / 255, alpha: dark ? pair.darkAlpha : pair.lightAlpha)
        }
    }
}

enum Onset {
    static let pageTint = Color(nsColor: Ink.color(GlassToken.page))
    static let sidebarTint = Color(nsColor: Ink.color(GlassToken.sidebar))
    static let popoverTint = Color(nsColor: Ink.color(GlassToken.popover))
    static let card = Color(nsColor: Ink.color(GlassToken.card))
    static let rim = Color(nsColor: Ink.color(GlassToken.rim))
    static let rule = Color(nsColor: Ink.color(GlassToken.rule))
    static let button = Color(nsColor: Ink.color(GlassToken.button))
    static let highlight = Color(nsColor: Ink.color(GlassToken.highlight))
    static let press = Color(nsColor: Ink.color(GlassToken.press))
    static let groove = Color(nsColor: Ink.color(GlassToken.groove))
    static let sidebarSymbol = Color(nsColor: Ink.color(GlassToken.sidebarSymbol))
    static let navigation = Color(nsColor: Ink.color(GlassToken.navigation))
    static let canvas = Color(nsColor: Ink.canvas)
    static let rail = Color(nsColor: Ink.rail)
    static let panel = Color(nsColor: Ink.panel)
    static let inset = Color(nsColor: Ink.inset)
    static let hover = Color(nsColor: Ink.hover)
    static let pressed = Color(nsColor: Ink.pressed)
    static let desktop = Color(nsColor: Ink.desktop)
    static let selection = Color(nsColor: Ink.selection)
    static let track = Color(nsColor: Ink.track)
    static let segment = Color(nsColor: Ink.segment)
    static let text = Color(nsColor: Ink.text)
    static let secondary = Color(nsColor: Ink.secondary)
    static let muted = Color(nsColor: Ink.muted)
    static let edge = Color(nsColor: Ink.edge)
    static let divider = Color(nsColor: Ink.divider)
    static let focus = Color(nsColor: Ink.focus)
    static let action = Color(nsColor: Ink.color(GlassToken.action))
    static let onAction = Color(nsColor: Ink.color(GlassToken.onAction))
    static let actionHover = Color(nsColor: Ink.color(GlassToken.actionHover))
    static let actionPressed = Color(nsColor: Ink.color(GlassToken.actionPressed))
    static let chosen = Color(nsColor: Ink.color(GlassToken.chosen))
    static let accent = Color(nsColor: Ink.accent)
    static let onAccent = Color(nsColor: Ink.onAccent)
    static let link = Color(nsColor: Ink.link)
    static let toggleOff = Color(nsColor: Ink.toggleOff)
    static let recording = Color(nsColor: Ink.recording)
    static let success = Color(nsColor: Ink.success)
    static let warning = Color(nsColor: Ink.warning)
    static let danger = Color(nsColor: Ink.danger)
    static let close = Color(nsColor: Ink.close)
    static let minimize = Color(nsColor: Ink.minimize)
    static let zoom = Color(nsColor: Ink.zoom)
}

enum Space {
    static let hairline: CGFloat = DesignTokens.Space.hairline
    static let optical: CGFloat = DesignTokens.Space.optical
    static let bar: CGFloat = DesignTokens.Space.bar
    static let unit: CGFloat = DesignTokens.Space.unit
    static let tight: CGFloat = DesignTokens.Space.tight
    static let small: CGFloat = DesignTokens.Space.small
    static let inset: CGFloat = DesignTokens.Space.inset
    static let gap: CGFloat = DesignTokens.Space.gap
    static let row: CGFloat = DesignTokens.Space.row
    static let menu: CGFloat = DesignTokens.Space.menu
    static let section: CGFloat = DesignTokens.Space.section
    static let large: CGFloat = DesignTokens.Space.large
    static let page: CGFloat = DesignTokens.Space.page
    static let group: CGFloat = DesignTokens.Space.group
    static let setup: CGFloat = DesignTokens.Space.setup
    static let block: CGFloat = DesignTokens.Space.block
    /// Above and below a row of a card.
    static let card: CGFloat = DesignTokens.Space.card
}

enum Radius {
    static let card: CGFloat = GlassToken.cardRadius
    static let badge: CGFloat = DesignTokens.Radius.badge
    static let control: CGFloat = DesignTokens.Radius.control
    static let row: CGFloat = GlassToken.rowRadius
    static let sample: CGFloat = DesignTokens.Radius.sample
    static let strip: CGFloat = DesignTokens.Radius.strip
    static let menu: CGFloat = DesignTokens.Radius.menu
    static let window: CGFloat = GlassToken.windowRadius
}

enum LayoutSize {
    static let statusItem: CGFloat = DesignTokens.Layout.statusItem
    static let window = CGSize(width: DesignTokens.Layout.windowWidth, height: GlassToken.windowHeight)
    static let compactWindow = CGSize(width: window.width - rail + compactRail, height: setup.height)
    static let setup = CGSize(width: DesignTokens.Layout.setupWidth, height: DesignTokens.Layout.setupHeight)
    static let rail: CGFloat = DesignTokens.Layout.rail
    static let compactRail: CGFloat = DesignTokens.Layout.compactRailMac
    static let pageMargin: CGFloat = DesignTokens.Layout.pageMargin
    static let navRow: CGFloat = Space.group
    static let appIcon: CGFloat = DesignTokens.Layout.appIcon
    static let appIconSmall: CGFloat = DesignTokens.Layout.appIconSmall
    static let settingRow: CGFloat = DesignTokens.Layout.settingRow
    static let settingRowHelp: CGFloat = DesignTokens.Layout.settingRowHelp
    static let pageWidth: CGFloat = DesignTokens.Layout.pageWidth
    static let popover: CGFloat = DesignTokens.Layout.popover
    static let correction: CGFloat = DesignTokens.Layout.correction
    static let control: CGFloat = DesignTokens.Layout.control
    static let field: CGFloat = DesignTokens.Layout.field
    static let target: CGFloat = DesignTokens.Layout.target
    static let keyHeight: CGFloat = DesignTokens.Layout.keyHeight
    static let badge: CGFloat = DesignTokens.Layout.badge
    static let dot: CGFloat = DesignTokens.Layout.dot
    static let search: CGFloat = DesignTokens.Layout.search
    static let header: CGFloat = GlassToken.headerHeight
    static let empty: CGFloat = DesignTokens.Layout.empty
    static let sheet: CGFloat = DesignTokens.Layout.sheet
    static let sheetList: CGFloat = DesignTokens.Layout.sheetList
    static let textArea: CGFloat = DesignTokens.Layout.textArea
    static let toggle = CGSize(width: DesignTokens.Layout.toggleWidth, height: DesignTokens.Layout.toggleHeight)
    static let thumb: CGFloat = DesignTokens.Layout.thumb
    static let progress: CGFloat = DesignTokens.Layout.progress
    static let strip = CGSize(width: DesignTokens.Bar.width, height: DesignTokens.Bar.height)
}

enum TypeSize {
    static let small: CGFloat = DesignTokens.TypeSize.small
    static let control: CGFloat = DesignTokens.TypeSize.control
    static let label: CGFloat = DesignTokens.TypeSize.label
    static let entry: CGFloat = DesignTokens.TypeSize.entry
    static let intro: CGFloat = DesignTokens.TypeSize.intro
    static let selected: CGFloat = DesignTokens.TypeSize.selected
    static let prompt: CGFloat = DesignTokens.TypeSize.prompt
    static let section: CGFloat = DesignTokens.TypeSize.section
    static let blocker: CGFloat = DesignTokens.TypeSize.blocker
    static let brand: CGFloat = DesignTokens.TypeSize.brand
    static let page: CGFloat = GlassToken.heading
}

/// The five roles of the interface, and the few larger sizes of setup and sheets.
enum Type {
    static let page = Font.system(size: TypeSize.page, weight: DesignTokens.TypeWeight.bold)
    static let blocker = Font.system(size: TypeSize.blocker, weight: DesignTokens.TypeWeight.semibold)
    static let section = Font.system(size: TypeSize.section, weight: DesignTokens.TypeWeight.semibold)
    static let intro = Font.system(size: TypeSize.intro)
    /// Words the user said. Use `.words()`, which also sets the line height.
    static let entry = Font.system(size: TypeSize.entry)
    /// Row label and navigation.
    static let label = Font.system(size: TypeSize.label)
    /// Help, time, app and mode.
    static let body = Font.system(size: TypeSize.control)
    /// Group name, button, value.
    static let control = body.weight(DesignTokens.TypeWeight.medium)
    static let key = NSFont.systemFont(ofSize: TypeSize.control, weight: DesignTokens.TypeWeight.AppKit.medium)

    /// The space AppKit leaves beside the text of an editor.
    static let editorInset = NSTextContainer().lineFragmentPadding
    /// What a line of `entry` needs on top of its own height, and one of `body`.
    static let entryLeading = DesignTokens.TypeSize.lineEntry - ownHeight(TypeSize.entry)
    static let bodyLeading = DesignTokens.TypeSize.lineControl - ownHeight(TypeSize.control)

    private static func ownHeight(_ size: CGFloat) -> CGFloat {
        let font = NSFont.systemFont(ofSize: size)
        return ceil(font.ascender - font.descender + font.leading)
    }
}

enum Motion {
    static let curve = UnitCurve.bezier(
        startControlPoint: UnitPoint(x: DesignTokens.Motion.curveC1X, y: DesignTokens.Motion.curveC1Y),
        endControlPoint: UnitPoint(x: DesignTokens.Motion.curveC2X, y: DesignTokens.Motion.curveC2Y)
    )
    static let change = Animation.timingCurve(curve, duration: DesignTokens.DurationSeconds.change)
    static let pointer = Animation.timingCurve(
        DesignTokens.Motion.pointerC1X, DesignTokens.Motion.pointerC1Y,
        DesignTokens.Motion.pointerC2X, DesignTokens.Motion.pointerC2Y,
        duration: DesignTokens.DurationSeconds.pointer
    )
    static let pressed: CGFloat = DesignTokens.Motion.pressedScale
    // AppKit drawings and window opacity need the same finite, cancellable clock.
    static func play(for duration: Double, draw: @escaping (CGFloat) -> Void) -> Task<Void, Never> {
        let start = CACurrentMediaTime()
        return Task {
            while !Task.isCancelled {
                let fraction = min(1, (CACurrentMediaTime() - start) / duration)
                draw(fraction)
                if fraction == 1 { return }
                try? await Task.sleep(for: .milliseconds(12))
            }
        }
    }

    static var mouse: Bool {
        switch NSApp.currentEvent?.type {
        case .leftMouseDown, .leftMouseUp, .leftMouseDragged, .mouseEntered, .mouseExited, .mouseMoved: true
        default: false
        }
    }
}

private struct ChangeMotion<Value: Equatable>: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduce
    let value: Value
    let curve: Animation

    func body(content: Content) -> some View {
        content.animation(reduce ? nil : curve, value: value)
    }
}

extension View {
    func motion(_ value: some Equatable, curve: Animation = Motion.change) -> some View {
        modifier(ChangeMotion(value: value, curve: curve))
    }

    func onset(_ store: Store) -> some View {
        environment(store).font(Type.body).lineSpacing(Type.bodyLeading).foregroundStyle(Onset.text).tint(Onset.accent)
            .buttonStyle(.other).toggleStyle(SwitchControl())
    }
    func windowSurface() -> some View {
        clipShape(.rect(cornerRadius: Radius.window))
    }
    func muted() -> some View { foregroundStyle(Onset.muted) }
    /// The words the user said, on lines 22 high.
    func words() -> some View {
        font(Type.entry).lineSpacing(Type.entryLeading).padding(.vertical, Type.entryLeading / 2)
    }
    func oneLine(_ full: String) -> some View {
        lineLimit(1).truncationMode(.tail).help(full)
    }
    /// For a `TextEditor`: Tab leaves it, and its text starts where that of other fields does.
    func editorNavigation() -> some View {
        padding(.horizontal, -Type.editorInset).onKeyPress(keys: [.tab, KeyEquivalent("\u{19}")]) { press in
            guard press.modifiers.subtracting(.shift).isEmpty, let window = NSApp.keyWindow else { return .ignored }
            if press.modifiers.contains(.shift) { window.selectPreviousKeyView(nil) }
            else { window.selectNextKeyView(nil) }
            return .handled
        }
    }
}

extension Store {
    func binding<Value>(_ key: WritableKeyPath<Settings, Value>) -> Binding<Value> {
        Binding(get: { self.settings[keyPath: key] }, set: { value in self.update { $0[keyPath: key] = value } })
    }
}

/// `concealed` marks the text as a secret, so clipboard managers that follow nspasteboard.org
/// do not keep it.
@discardableResult func copyText(_ text: String, concealed: Bool = false) -> Bool {
    let pasteboard = deliveryBoard
    pasteboard.clearContents()
    guard pasteboard.setString(text, forType: .string) else { return false }
    if concealed { pasteboard.setString("", forType: NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")) }
    return true
}

var deliveryBoard: NSPasteboard {
    if let name = ProcessInfo.processInfo.environment["INFLECT_PASTEBOARD"], !name.isEmpty {
        return NSPasteboard(name: .init(name))
    }
    return .general
}

enum StripLayout {
    static let compact = CGSize(width: DesignTokens.Bar.compactWidth, height: DesignTokens.Bar.compactHeight)
    static let control: CGFloat = DesignTokens.Bar.control
    static let stopGlyph: CGFloat = DesignTokens.Bar.stopGlyph
    static let stopGlyphRadius: CGFloat = DesignTokens.Bar.stopGlyphRadius
    static let inset: CGFloat = DesignTokens.Bar.inset
    static let gap: CGFloat = DesignTokens.Bar.gap
    static let symbol: CGFloat = DesignTokens.Bar.symbol
}

/// The card below the menu bar or around the notch.
enum AlertLayout {
    static let width: CGFloat = DesignTokens.Bar.alertWidth
    static let row: CGFloat = DesignTokens.Bar.alertRow
    static let button: CGFloat = DesignTokens.Bar.alertButton
    static let pad: CGFloat = DesignTokens.Bar.alertPad
    static let title: CGFloat = DesignTokens.TypeSize.lineLabel
    static let gap: CGFloat = Space.gap

    /// Between the times of a list and its titles.
    static let whenGap: CGFloat = DesignTokens.Bar.alertWhenGap

    /// From the top of the title to the end of the buttons, where it has any.
    static func content(_ lines: Int, buttons: Bool = true) -> CGFloat {
        title + (lines == 0 ? 0 : Space.optical + CGFloat(lines) * row) + (buttons ? gap + button : 0)
    }
}

/// The bar around the notch of a MacBook.
enum NotchLayout {
    static let ear: CGFloat = DesignTokens.Bar.notchEar
    static let flare: CGFloat = DesignTokens.Bar.notchFlare
    static let radius: CGFloat = DesignTokens.Bar.notchRadius
    static let radiusOpen: CGFloat = DesignTokens.Bar.notchRadiusOpen
    static let inset: CGFloat = DesignTokens.Bar.notchInset
    static let button: CGFloat = DesignTokens.Bar.notchButton
    static let stop: CGFloat = DesignTokens.Bar.notchStop
    static let stopGlyph: CGFloat = DesignTokens.Bar.notchStopGlyph
    static let wave: CGFloat = DesignTokens.Bar.notchWave
    static let wide: CGFloat = DesignTokens.Bar.notchWide
    static let row: CGFloat = DesignTokens.TypeSize.lineLabel

    static func width(_ notch: CGSize) -> CGFloat { notch.width + 2 * ear }
    /// How far it opens below the notch.
    static func drop(_ lines: Int) -> CGFloat {
        lines == 0 ? 0 : lines == 1 ? DesignTokens.Bar.notchLine : DesignTokens.Bar.notchLines
    }
}
