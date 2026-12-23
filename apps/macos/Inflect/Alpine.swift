import SwiftUI

enum Ink {
    static let proofPlate = color(DesignTokens.Colors.proofPlate)
    static let iconPlate = color(DesignTokens.Colors.iconPlate)
    static let signaturePlate = color(DesignTokens.Colors.signaturePlate)
    static let canvas = color(DesignTokens.Colors.canvas)
    static let rail = color(DesignTokens.Colors.rail)
    static let panel = color(DesignTokens.Colors.panel)
    static let inset = color(DesignTokens.Colors.inset)
    static let hover = color(DesignTokens.Colors.hover)
    static let pressed = color(DesignTokens.Colors.pressed)
    static let desktop = color(DesignTokens.Colors.desktop)
    static let selection = color(DesignTokens.Colors.selection)
    static let text = color(DesignTokens.Colors.text)
    static let secondary = color(DesignTokens.Colors.secondary)
    static let muted = color(DesignTokens.Colors.muted)
    static let controlEdge = color(DesignTokens.Colors.controlEdge)
    static let divider = color(DesignTokens.Colors.divider)
    static let focus = color(DesignTokens.Colors.focus)
    static let accent = color(DesignTokens.Colors.accent)
    static let onAccent = color(DesignTokens.Colors.onAccent)
    static let danger = color(DesignTokens.Colors.danger)
    static let actionHover = color(DesignTokens.Colors.actionHover)
    static let actionPressed = color(DesignTokens.Colors.actionPressed)
    static let close = color(DesignTokens.Colors.close)
    static let minimize = color(DesignTokens.Colors.minimize)
    static let zoom = color(DesignTokens.Colors.zoom)

    private static func color(_ pair: DesignTokens.ColorPair) -> NSColor {
        NSColor(name: nil) { appearance in
            let hex = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? pair.dark : pair.light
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
}

enum Radius {
    static let signal: CGFloat = DesignTokens.Radius.signal
    static let badge: CGFloat = DesignTokens.Radius.badge
    static let control: CGFloat = DesignTokens.Radius.control
    static let row: CGFloat = DesignTokens.Radius.row
    static let sample: CGFloat = DesignTokens.Radius.sample
    static let strip: CGFloat = DesignTokens.Radius.strip
    static let menu: CGFloat = DesignTokens.Radius.menu
    static let window: CGFloat = DesignTokens.Radius.window
}

enum LayoutSize {
    static let statusItem: CGFloat = DesignTokens.Layout.statusItem
    static let window = CGSize(width: DesignTokens.Layout.windowWidth, height: DesignTokens.Layout.windowHeight)
    static let compactWindow = CGSize(width: window.width - rail + compactRail, height: setup.height)
    static let setup = CGSize(width: DesignTokens.Layout.setupWidth, height: DesignTokens.Layout.setupHeight)
    static let rail: CGFloat = DesignTokens.Layout.rail
    static let compactRail: CGFloat = DesignTokens.Layout.compactRail
    static let pageWidth: CGFloat = DesignTokens.Layout.pageWidth
    static let popover: CGFloat = DesignTokens.Layout.popover
    static let correction: CGFloat = DesignTokens.Layout.correction
    static let control: CGFloat = DesignTokens.Layout.control
    static let field: CGFloat = DesignTokens.Layout.field
    static let target: CGFloat = DesignTokens.Layout.target
    static let primary: CGFloat = DesignTokens.Layout.primary
    static let key: CGFloat = DesignTokens.Layout.key
    static let keyHeight: CGFloat = DesignTokens.Layout.keyHeight
    static let badge: CGFloat = DesignTokens.Layout.badge
    static let dot: CGFloat = DesignTokens.Layout.dot
    static let search: CGFloat = DesignTokens.Layout.search
    static let header: CGFloat = DesignTokens.Layout.header
    static let empty: CGFloat = DesignTokens.Layout.empty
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
    static let page: CGFloat = DesignTokens.TypeSize.page
}

enum Type {
    static let page = Font.system(size: TypeSize.page, weight: DesignTokens.TypeWeight.semibold)
    static let blocker = Font.system(size: TypeSize.blocker, weight: DesignTokens.TypeWeight.semibold)
    static let section = Font.system(size: TypeSize.section, weight: DesignTokens.TypeWeight.semibold)
    static let intro = Font.system(size: TypeSize.intro)
    static let entry = Font.system(size: TypeSize.entry)
    static let label = Font.system(size: TypeSize.label)
    static let body = Font.system(size: TypeSize.control)
    static let small = Font.system(size: TypeSize.small)
    static let caption = small.weight(DesignTokens.TypeWeight.medium)
    static let key = NSFont.monospacedSystemFont(ofSize: TypeSize.small, weight: DesignTokens.TypeWeight.AppKit.medium)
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

/// Draws the scroll bar in the empty margin beside the page, not over the controls at its right
/// edge. The content keeps its place with both kinds of scroll bar, and with none.
private struct ScrollerInMargin: ViewModifier {
    let margin: CGFloat
    @State private var taken: CGFloat = 0

    func body(content: Content) -> some View {
        content.contentMargins(.trailing, max(0, margin - taken), for: .scrollContent)
            .background(ScrollerWidth(taken: $taken))
            .padding(.trailing, -margin)
    }
}

/// The width a scroll bar takes from the content. One that is always shown takes it only while the
/// content is too long to fit, and a floating one never does.
private struct ScrollerWidth: NSViewRepresentable {
    @Binding var taken: CGFloat

    func makeNSView(context: Context) -> Probe { Probe() }
    func updateNSView(_ view: Probe, context: Context) { view.report = { if taken != $0 { taken = $0 } } }

    final class Probe: NSView {
        var report: (CGFloat) -> Void = { _ in }
        private weak var clip: NSClipView?

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func layout() {
            super.layout()
            if clip?.window == nil { find() }
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            // The scroll view beside this one can arrive later in the same pass.
            DispatchQueue.main.async { [weak self] in self?.find() }
        }

        private func find() {
            guard window != nil else { return }
            let center = convert(CGPoint(x: bounds.midX, y: bounds.midY), to: nil)
            var parent = superview
            var found: NSScrollView?
            while let view = parent, found == nil {
                found = Self.scrollView(in: view, at: center)
                parent = view.superview
            }
            guard let next = found?.contentView, next !== clip else { return }
            NotificationCenter.default.removeObserver(self)
            clip = next
            next.postsFrameChangedNotifications = true
            NotificationCenter.default.addObserver(self, selector: #selector(measure),
                name: NSView.frameDidChangeNotification, object: next)
            measure()
        }

        private static func scrollView(in view: NSView, at center: CGPoint) -> NSScrollView? {
            if let scroll = view as? NSScrollView {
                return scroll.convert(scroll.bounds, to: nil).contains(center) ? scroll : nil
            }
            for child in view.subviews {
                if let scroll = scrollView(in: child, at: center) { return scroll }
            }
            return nil
        }

        @objc private func measure() {
            // Changing the margin inside the layout that reported it would be dropped.
            DispatchQueue.main.async { [weak self] in
                guard let self, let clip, let scroll = clip.enclosingScrollView else { return }
                report(scroll.bounds.width - clip.frame.width)
            }
        }
    }
}

extension View {
    /// For every ScrollView. `margin` is empty space the parent leaves at the right.
    func scrollerInMargin(_ margin: CGFloat = Space.menu) -> some View { modifier(ScrollerInMargin(margin: margin)) }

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
    @Environment(Store.self) private var store
    @State private var hovered = false
    let title: String
    @Binding var query: String
    /// Edit > Find in History puts the caret in this field.
    var history = false
    @FocusState private var focused: Bool
    private var highlighted: Bool { focused || interaction == .focus }
    var width = LayoutSize.search
    var body: some View {
        HStack(spacing: Space.small) {
            Image(systemName: "magnifyingglass").muted().accessibilityHidden(true)
            TextField(title, text: $query, prompt: Text(title).foregroundColor(Onset.muted))
                .textFieldStyle(.plain).focused($focused).accessibilityLabel(title)
                .onExitCommand { query = ""; focused = false }
                .onAppear(perform: find).onChange(of: store.findInHistory, find)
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

    private func find() {
        guard history, store.findInHistory else { return }
        store.findInHistory = false
        focused = true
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
                        .motion(configuration.fractionCompleted, curve: .linear(duration: DesignTokens.DurationSeconds.progress))
                }
        }.frame(height: LayoutSize.progress)
    }
}

enum StripLayout {
    static let compact = CGSize(width: DesignTokens.Bar.compactWidth, height: DesignTokens.Bar.compactHeight)
    static let control: CGFloat = DesignTokens.Bar.control
    static let label: CGFloat = DesignTokens.Bar.labelInset
    static let recoveryWidth: CGFloat = DesignTokens.Bar.recoveryWidth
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
