import SwiftUI

enum Ink {
    static let proofPlate = color(0xD9DBDF, 0xD9DBDF)
    static let iconPlate = color(0xE6E6E8, 0xE6E6E8)
    static let signaturePlate = color(0x242426, 0x242426)
    static let canvas = color(0xFAF9F6, 0x292826)
    static let rail = color(0xF1F0EC, 0x232220)
    static let panel = color(0xF2F1ED, 0x32312F)
    static let inset = color(0xEFEDE9, 0x363532)
    static let hover = color(0xEAE8E3, 0x3A3936)
    static let pressed = color(0xDFDDD7, 0x474543)
    static let desktop = color(0xE4E2DD, 0x393735)
    static let selection = color(0xE5E3DD, 0x41403D)
    static let text = color(0x262521, 0xF5F3EF)
    static let secondary = color(0x44423E, 0xDFDCD6)
    static let muted = color(0x5F5B55, 0xBFBAB2)
    static let controlEdge = color(0x76736C, 0xA6A099)
    static let divider = color(0xE6E4DE, 0x403F3C)
    static let focus = color(0x34322D, 0xEEECE6)
    static let accent = color(0x625387, 0xBEB1DB)
    static let onAccent = color(0xFCFAFF, 0x272237)
    static let danger = color(0x913D40, 0xF0B0A9)
    static let actionHover = color(0x574878, 0xCDC1E7)
    static let actionPressed = color(0x483A68, 0xAD9DCD)
    static let close = color(0xFF5F57, 0xFF5F57)
    static let minimize = color(0xFEBC2E, 0xFEBC2E)
    static let zoom = color(0x28C840, 0x28C840)

    private static func color(_ light: Int, _ dark: Int) -> NSColor {
        NSColor(name: nil) { appearance in
            let hex = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light
            return NSColor(srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat(hex >> 8 & 255) / 255,
                           blue: CGFloat(hex & 255) / 255, alpha: 1)
        }
    }
}

enum Onset {
    static let positive = Color.black, reversed = Color.white
    static let proofPlate = Color(nsColor: Ink.proofPlate), iconPlate = Color(nsColor: Ink.iconPlate)
    static let signaturePlate = Color(nsColor: Ink.signaturePlate)
    static let canvas = Color(nsColor: Ink.canvas)
    static let rail = Color(nsColor: Ink.rail)
    static let panel = Color(nsColor: Ink.panel)
    static let inset = Color(nsColor: Ink.inset)
    static let hover = Color(nsColor: Ink.hover)
    static let pressed = Color(nsColor: Ink.pressed)
    static let desktop = Color(nsColor: Ink.desktop)
    static let selection = Color(nsColor: Ink.selection)
    static let text = Color(nsColor: Ink.text)
    static let secondary = Color(nsColor: Ink.secondary)
    static let muted = Color(nsColor: Ink.muted)
    static let controlEdge = Color(nsColor: Ink.controlEdge)
    static let divider = Color(nsColor: Ink.divider)
    static let focus = Color(nsColor: Ink.focus)
    static let accent = Color(nsColor: Ink.accent)
    static let onAccent = Color(nsColor: Ink.onAccent)
    static let danger = Color(nsColor: Ink.danger)
    static let actionHover = Color(nsColor: Ink.actionHover)
    static let actionPressed = Color(nsColor: Ink.actionPressed)
}

enum Space {
    static let hairline: CGFloat = 1, optical: CGFloat = 2, bar: CGFloat = 3, unit: CGFloat = 4
    static let tight: CGFloat = 6, small: CGFloat = 8, inset: CGFloat = 10, gap: CGFloat = 12
    static let row: CGFloat = 16, menu: CGFloat = 20, section: CGFloat = 24, large: CGFloat = 28
    static let page: CGFloat = 32, group: CGFloat = 36, setup: CGFloat = 40, block: CGFloat = 48
}

enum Radius {
    static let signal: CGFloat = 2, badge: CGFloat = 5, control: CGFloat = 7
    static let row: CGFloat = 8, sample: CGFloat = 12, strip: CGFloat = 24, menu: CGFloat = 14, window: CGFloat = 14
}

enum LayoutSize {
    static let statusItem: CGFloat = 32
    static let window = CGSize(width: 960, height: 664)
    static let compactWindow = CGSize(width: window.width - rail + compactRail, height: setup.height)
    static let setup = CGSize(width: 680, height: 564)
    static let rail: CGFloat = 196, compactRail: CGFloat = 60, pageWidth: CGFloat = 700
    static let popover: CGFloat = 376, correction: CGFloat = 414
    static let control: CGFloat = 30, field: CGFloat = 36, target: CGFloat = 28, primary: CGFloat = 34
    static let key: CGFloat = 72, keyHeight: CGFloat = 24, badge: CGFloat = 22, dot: CGFloat = 6
    static let search: CGFloat = 228, header: CGFloat = 80, empty: CGFloat = 350
    static let toggle = CGSize(width: 32, height: 18)
    static let thumb: CGFloat = 12, progress: CGFloat = 5
    static let strip = CGSize(width: 544, height: 64)
}

enum TypeSize {
    static let small: CGFloat = 12, control: CGFloat = 13, label: CGFloat = 14
    static let entry: CGFloat = 15, intro: CGFloat = 16, selected: CGFloat = 17, prompt: CGFloat = 18
    static let section: CGFloat = 20, blocker: CGFloat = 22, brand: CGFloat = 24, page: CGFloat = 26
}

enum Type {
    static let page = Font.system(size: TypeSize.page, weight: .semibold)
    static let blocker = Font.system(size: TypeSize.blocker, weight: .semibold)
    static let section = Font.system(size: TypeSize.section, weight: .semibold)
    static let intro = Font.system(size: TypeSize.intro)
    static let entry = Font.system(size: TypeSize.entry)
    static let label = Font.system(size: TypeSize.label)
    static let body = Font.system(size: TypeSize.control)
    static let small = Font.system(size: TypeSize.small)
    static let caption = small.weight(.medium)
    static let key = NSFont.monospacedSystemFont(ofSize: TypeSize.small, weight: .medium)
}

enum Motion {
    static let curve = UnitCurve.bezier(startControlPoint: UnitPoint(x: 0.22, y: 0.7), endControlPoint: UnitPoint(x: 0.26, y: 1))
    static let change = Animation.timingCurve(curve, duration: 0.18)
    static let pointer = Animation.timingCurve(0.23, 1, 0.32, 1, duration: 0.12)
    static let pressed: CGFloat = 0.97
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
        environment(store).font(Type.body).foregroundStyle(Onset.text).tint(Onset.secondary)
            .buttonStyle(ActionButton()).toggleStyle(SwitchControl())
    }
    func card(_ radius: CGFloat = Radius.row) -> some View {
        background(Onset.panel, in: .rect(cornerRadius: radius))
    }
    func selectionFill(_ selected: Bool) -> some View {
        background(selected ? Onset.selection : .clear, in: .rect(cornerRadius: Radius.row))
    }
    func windowSurface() -> some View {
        background(Onset.canvas).clipShape(.rect(cornerRadius: Radius.window))
    }
    func field() -> some View {
        textFieldStyle(.plain).font(Type.label).padding(.horizontal, Space.gap)
            .frame(height: LayoutSize.field).background(Onset.inset, in: .rect(cornerRadius: Radius.control))
            .modifier(FieldOutline())
    }
    func editorNavigation() -> some View {
        onKeyPress(keys: [.tab, KeyEquivalent("\u{19}")]) { press in
            guard press.modifiers.subtracting(.shift).isEmpty, let window = NSApp.keyWindow else { return .ignored }
            if press.modifiers.contains(.shift) { window.selectPreviousKeyView(nil) }
            else { window.selectNextKeyView(nil) }
            return .handled
        }
    }
    func action(height: CGFloat = LayoutSize.control) -> some View {
        buttonStyle(ActionButton(primary: true, height: height))
    }
    func link() -> some View {
        buttonStyle(QuietButton()).fontWeight(.medium)
    }
    func muted() -> some View { foregroundStyle(Onset.muted) }
    func captionLabel(_ color: Color = Onset.muted) -> some View {
        font(Type.caption).foregroundStyle(color)
    }
    func sectionTitle(_ height: CGFloat = Space.setup) -> some View {
        font(Type.body.weight(.semibold)).foregroundStyle(Onset.secondary).frame(maxWidth: .infinity, minHeight: height, alignment: .leading)
    }
    func pill() -> some View {
        font(Type.small.weight(.medium)).foregroundStyle(Onset.secondary)
            .padding(.horizontal, Space.small).frame(height: LayoutSize.badge)
            .background(Onset.hover, in: .rect(cornerRadius: Radius.badge))
    }
    func labeled(_ label: String, group: Bool = false) -> some View {
        VStack(alignment: .leading, spacing: Space.small) {
            Text(label).font(Type.label.weight(.medium)).frame(height: Space.menu)
            if group { self } else { accessibilityLabel(label) }
        }
    }
    func oneLine(_ full: String) -> some View {
        lineLimit(1).truncationMode(.tail).help(full)
    }
}

struct Rule: View {
    var body: some View { Onset.divider.frame(height: Space.hairline).accessibilityHidden(true) }
}

struct Brand: View {
    var size: CGFloat = TypeSize.page
    var body: some View {
        Onset.text.frame(width: size, height: size)
            .mask(Image(nsImage: NSImage(named: "Mark")!).resizable()).accessibilityHidden(true)
    }
}

struct Keycap: View {
    let text: String
    var body: some View {
        Text(text).font(Font(Type.key)).fixedSize().padding(.horizontal, Space.small)
            .frame(minWidth: LayoutSize.key, minHeight: LayoutSize.keyHeight)
            .background(Onset.panel, in: .rect(cornerRadius: Radius.control))
            .overlay(RoundedRectangle(cornerRadius: Radius.control).strokeBorder(Onset.divider))
    }
}

struct PageHeader<Trailing: View>: View {
    let title: String
    @ViewBuilder let trailing: () -> Trailing
    var body: some View {
        HStack(spacing: Space.inset) {
            Text(title).font(Type.page).tracking(-TypeSize.page * 0.03).accessibilityAddTraits(.isHeader)
            Spacer()
            trailing()
        }.padding(.top, Space.small).frame(height: LayoutSize.header)
    }
}

enum Interaction: String, CaseIterable {
    case normal = "Default", hover = "Hover", focus = "Focus", active = "Active", disabled = "Disabled"
}

extension EnvironmentValues {
    @Entry var previewInteraction: Interaction = .normal
}

struct SearchField: View {
    @Environment(\.previewInteraction) private var interaction
    @State private var hovered = false
    let title: String
    @Binding var query: String
    @FocusState private var focused: Bool
    private var highlighted: Bool { focused || interaction == .focus }
    var width = LayoutSize.search
    var body: some View {
        HStack(spacing: Space.small) {
            Image(systemName: "magnifyingglass").muted().accessibilityHidden(true)
            TextField(title, text: $query, prompt: Text(title).foregroundColor(Onset.muted))
                .textFieldStyle(.plain).focused($focused).accessibilityLabel(title)
                .onExitCommand { query = ""; focused = false }
            if !query.isEmpty {
                Button("Clear search", systemImage: "xmark.circle.fill") { query = "" }
                    .labelStyle(.iconOnly).buttonStyle(QuietButton())
            }
        }.padding(.horizontal, Space.inset).frame(width: width, height: LayoutSize.control)
            .background(hovered || interaction == .hover ? Onset.hover : Onset.inset, in: .rect(cornerRadius: Radius.control))
            .overlay(RoundedRectangle(cornerRadius: Radius.control).strokeBorder(highlighted ? Onset.focus : .clear,
                lineWidth: highlighted ? Space.optical : Space.hairline).allowsHitTesting(false))
            .motion(hovered, curve: Motion.pointer)
            .onHover { hovered = $0 }
    }
}

struct EmptyPage<Footer: View>: View {
    let symbol: String
    let title: String
    let message: String
    @ViewBuilder let footer: () -> Footer
    var body: some View {
        VStack(spacing: Space.row) {
            Image(systemName: symbol).font(Type.page).foregroundStyle(Onset.muted).accessibilityHidden(true)
            Text(title).font(Type.section)
            Text(message).font(Type.label).lineSpacing(Space.unit).muted().multilineTextAlignment(.center)
                .frame(width: LayoutSize.empty)
            footer().padding(.top, Space.small)
        }.padding(.bottom, Space.block).frame(maxWidth: .infinity, maxHeight: .infinity)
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


struct FieldOutline: ViewModifier {
    var radius: CGFloat = Radius.control
    @FocusState private var focused: Bool
    func body(content: Content) -> some View {
        content.focused($focused)
            .overlay(RoundedRectangle(cornerRadius: radius).strokeBorder(focused ? Onset.focus : .clear,
                lineWidth: focused ? Space.optical : Space.hairline).allowsHitTesting(false))
    }
}

struct QuietButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.frame(minWidth: LayoutSize.target, minHeight: LayoutSize.target)
            .modifier(ButtonFeedback(pressed: configuration.isPressed))
    }
}

struct ActionButton: ButtonStyle {
    var primary = false
    var height = LayoutSize.control

    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(Type.body.weight(.medium)).padding(.horizontal, Space.gap).frame(height: height)
            .modifier(ButtonFeedback(pressed: configuration.isPressed, filled: true, primary: primary))
    }
}

private struct ButtonFeedback: ViewModifier {
    @Environment(\.previewInteraction) private var interaction
    let pressed: Bool
    private var down: Bool { pressed || interaction == .active }
    private var over: Bool { hovered || interaction == .hover }
    var filled = false
    var primary = false
    @Environment(\.isEnabled) private var enabled
    @Environment(\.isFocused) private var focused
    @Environment(\.accessibilityReduceMotion) private var reduce
    @State private var hovered = false

    private var fill: Color {
        if !enabled { return filled ? Onset.inset : .clear }
        if primary { return down ? Onset.actionPressed : over ? Onset.actionHover : Onset.accent }
        if down { return Onset.pressed }
        if over { return Onset.hover }
        return filled ? Onset.inset : .clear
    }

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: Radius.control)
        let animate = !reduce && Motion.mouse
        content
            .foregroundStyle(!enabled ? Onset.muted : primary ? Onset.onAccent : filled ? Onset.text : Onset.secondary)
            .background(fill, in: shape)
            .overlay {
                if (focused || interaction == .focus) && enabled {
                    shape.stroke(Onset.focus, lineWidth: Space.optical).padding(-Space.optical).allowsHitTesting(false)
                }
            }
            .opacity(enabled ? 1 : 0.46)
            .contentShape(shape)
            .scaleEffect(pressed && animate ? Motion.pressed : 1)
            .motion(pressed, curve: Motion.pointer)
            .motion(hovered, curve: Motion.pointer)
            .onHover { hovered = $0 }
    }
}

struct SwitchControl: ToggleStyle {
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var reduce

    func makeBody(configuration: Configuration) -> some View {
        let on = configuration.isOn
        Button { configuration.isOn.toggle() } label: {
            HStack {
                Capsule().fill(enabled && on ? Onset.secondary : Onset.controlEdge)
                    .frame(width: LayoutSize.toggle.width, height: LayoutSize.toggle.height)
                    .overlay(alignment: .leading) {
                        Circle().fill(Onset.canvas)
                            .frame(width: LayoutSize.thumb, height: LayoutSize.thumb)
                            .offset(x: on ? LayoutSize.toggle.width - LayoutSize.thumb - Space.bar : Space.bar)
                            .animation(!reduce && Motion.mouse ? Motion.pointer : nil, value: on)
                    }
            }.frame(minHeight: LayoutSize.target).contentShape(Rectangle())
        }.buttonStyle(QuietButton()).accessibilityRepresentation {
            Toggle(isOn: configuration.$isOn) { configuration.label }.toggleStyle(.switch)
        }
    }
}

struct Segments<Item: Hashable & RawRepresentable>: View where Item.RawValue == String {
    @Namespace private var highlight
    let items: [Item]
    @Binding var selection: Item
    let label: String
    @Environment(\.isEnabled) private var enabled
    @Environment(\.previewInteraction) private var interaction
    var body: some View {
        HStack(spacing: 0) {
            ForEach(items, id: \.self) { item in
                let active = item == selection
                Button { selection = item } label: {
                    Text(item.rawValue).font(Type.body.weight(active ? .semibold : .regular))
                        .foregroundStyle(!enabled ? Onset.muted : active ? Onset.text : Onset.secondary)
                        .frame(maxWidth: .infinity, minHeight: LayoutSize.control - Space.unit)
                        .background {
                            if active {
                                RoundedRectangle(cornerRadius: Radius.row).fill(Onset.selection)
                                    .matchedGeometryEffect(id: "selection", in: highlight)
                            }
                        }
                        .contentShape(Rectangle())
                }.buttonStyle(QuietButton()).accessibilityAddTraits(active ? .isSelected : [])
                    .environment(\.previewInteraction, active ? interaction : .normal)
            }
        }.padding(Space.optical).background(Onset.panel, in: .rect(cornerRadius: Radius.row))
            .motion(selection)
            .accessibilityElement(children: .contain).accessibilityLabel(label)
    }
}

struct OnsetProgress: ProgressViewStyle {
    func makeBody(configuration: Configuration) -> some View {
        GeometryReader { geometry in
            RoundedRectangle(cornerRadius: Radius.signal).fill(Onset.divider)
                .overlay(alignment: .leading) {
                    RoundedRectangle(cornerRadius: Radius.signal).fill(Onset.secondary)
                        .frame(width: geometry.size.width * (configuration.fractionCompleted ?? 0))
                        .motion(configuration.fractionCompleted, curve: .linear(duration: 0.14))
                }
        }.frame(height: LayoutSize.progress)
    }
}

enum StripLayout {
    static let compact = CGSize(width: 352, height: 48)
    static let control: CGFloat = 32
    static let label: CGFloat = 48, recoveryWidth: CGFloat = 126
}

enum MenuLayout {
    static let header: CGFloat = 58, shortcut: CGFloat = 56, footer: CGFloat = 50
    static let blocker: CGFloat = 200, recent: CGFloat = 42
    static let correction: CGFloat = 196, confirmation: CGFloat = 58
    static let remember: CGFloat = 112

    static func modeWidth(_ mode: Mode) -> CGFloat {
        switch mode.kind {
        case .casual: 62
        case .clean, .raw, .custom: 55
        case .professional: 97
        case .prompt: 66
        }
    }
}

enum WorkspaceSize {
    static let brand: CGFloat = 60
    static let day: CGFloat = 48, row: CGFloat = 100, modeName: CGFloat = 151, modeAction: CGFloat = 89
    static let word: CGFloat = 228, source: CGFloat = 206, wordHeight: CGFloat = 58, find: CGFloat = 188
    static let modelAction: CGFloat = 148, modelSize: CGFloat = 98, modelHeight: CGFloat = 76
    static let library: CGFloat = 238, provider: CGFloat = 184, providerGap: CGFloat = 25
    static let tabs: CGFloat = 418, insertion: CGFloat = 288, microphone: CGFloat = 246
}

enum SetupSize {
    static let mark: CGFloat = 90, intro: CGFloat = 122, heading: CGFloat = 84, permission: CGFloat = 82
    static let model: CGFloat = 204, bytes: CGFloat = 82, option: CGFloat = 548, trial: CGFloat = 70
}

enum EditorSize {
    static let inset: CGFloat = 14, gap: CGFloat = 18, section: CGFloat = 22, paragraph: CGFloat = 5
    static let action: CGFloat = 46, preview: CGFloat = 144, modelInfo: CGFloat = 96, modelRow: CGFloat = 62
    static let option: CGFloat = 52, speechLanguage: CGFloat = 106, policy: CGFloat = 166, rewrite: CGFloat = 168
    static let instructions: CGFloat = 112, minimumOptions: CGFloat = 90, footer: CGFloat = 56
    static let correction: CGFloat = 155, correctionRow: CGFloat = 38, about: CGFloat = 576
    static let memory: CGFloat = 286, storageList: CGFloat = 400, shortcutBox: CGFloat = 68
    static let addModel: CGFloat = 512, storage: CGFloat = 468, shortcut: CGFloat = 456, sheet: CGFloat = 480
    static let word: CGFloat = 476, deletion: CGFloat = 416, licenseHeight: CGFloat = 440
    static let detail: CGFloat = 60, device: CGFloat = 50
    static let attribution: CGFloat = 56
}
