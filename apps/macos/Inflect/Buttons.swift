import SwiftUI

/// Every button of the app. `.main` at most once in a view, `.other` is the default, `.quiet` is text
/// only, `.icon` is a quiet square for a symbol, `.textLink` goes somewhere, `.row` is a whole row that
/// lights up under the pointer, and `.bare` only adds the focus ring.
struct OnsetButton: ButtonStyle {
    enum Kind { case main, other, quiet, icon, link, row, bare }
    let kind: Kind

    func makeBody(configuration: Configuration) -> some View {
        label(configuration)
            .modifier(ButtonFeedback(kind: kind, pressed: configuration.isPressed,
                                     destructive: configuration.role == .destructive))
    }

    @ViewBuilder private func label(_ configuration: Configuration) -> some View {
        switch kind {
        case .main, .other, .quiet:
            configuration.label.font(Type.body.weight(kind == .main ? DesignTokens.TypeWeight.semibold : DesignTokens.TypeWeight.medium))
                .lineLimit(1).imageScale(.small)
                .padding(.horizontal, Space.gap).frame(height: LayoutSize.control)
        case .icon:
            configuration.label.labelStyle(.iconOnly).font(Type.label)
                .frame(width: LayoutSize.control, height: LayoutSize.control)
        case .link:
            configuration.label.font(Type.control).frame(minHeight: LayoutSize.target)
        case .row, .bare:
            configuration.label
        }
    }
}

extension ButtonStyle where Self == OnsetButton {
    static var main: Self { Self(kind: .main) }
    static var other: Self { Self(kind: .other) }
    static var quiet: Self { Self(kind: .quiet) }
    static var icon: Self { Self(kind: .icon) }
    static var textLink: Self { Self(kind: .link) }
    static var row: Self { Self(kind: .row) }
    static var bare: Self { Self(kind: .bare) }
}

private struct ButtonFeedback: ViewModifier {
    @Environment(\.previewInteraction) private var interaction
    @Environment(\.isEnabled) private var enabled
    @Environment(\.isFocused) private var focused
    @Environment(\.revealed) private var revealed
    @Environment(\.accessibilityReduceMotion) private var reduce
    @State private var hovered = false
    /// VoiceOver skips a view that is fully transparent.
    private static let unseen = 0.01
    let kind: OnsetButton.Kind
    let pressed: Bool
    let destructive: Bool

    private var down: Bool { enabled && (pressed || interaction == .active) }
    private var over: Bool { enabled && (hovered || interaction == .hover) }
    private var scales: Bool {
        switch kind {
        case .main, .other, .quiet, .icon: true
        case .link, .row, .bare: false
        }
    }
    private var ink: AnyShapeStyle {
        switch kind {
        case .main: AnyShapeStyle(Onset.onAction)
        case .other: AnyShapeStyle(destructive ? Onset.danger : Onset.text)
        case .quiet, .icon: AnyShapeStyle(destructive ? Onset.danger : Onset.secondary)
        case .link: AnyShapeStyle(Onset.link)
        case .row, .bare: AnyShapeStyle(.foreground)
        }
    }
    private var fill: Color {
        switch kind {
        case .main: down ? Onset.actionPressed : over ? Onset.actionHover : Onset.action
        case .other: down ? Onset.press : over ? Onset.highlight : Onset.button
        case .quiet, .icon, .row: down ? Onset.highlight : over ? Onset.button : .clear
        case .link, .bare: .clear
        }
    }

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: scales ? LayoutSize.control / 2 : Radius.row)
        content
            .underline(kind == .link && over)
            .foregroundStyle(ink)
            .background(fill, in: shape)
            .overlay { if kind == .other { SurfaceEdge(shape: shape) } }
            .overlay {
                if (focused || interaction == .focus) && enabled {
                    shape.stroke(Onset.focus, lineWidth: Space.optical).padding(-Space.optical).allowsHitTesting(false)
                }
            }
            .opacity(!revealed && !focused ? Self.unseen : enabled ? 1 : DesignTokens.Motion.disabledOpacity)
            .contentShape(shape)
            .scaleEffect(scales && pressed && !reduce && Motion.mouse ? Motion.pressed : 1)
            .motion(pressed, curve: Motion.pointer)
            .motion(hovered, curve: Motion.pointer)
            .onHover { hovered = $0 }
    }
}

enum Interaction: String, CaseIterable {
    case normal = "Default", hover = "Hover", focus = "Focus", active = "Active", disabled = "Disabled"
}

extension EnvironmentValues {
    /// Draws a control in one of its states on the review boards.
    @Entry var previewInteraction: Interaction = .normal
    @Entry fileprivate var revealed = true
}

extension View {
    /// For symbol buttons at the right end of a row: the symbol, not its square, ends where the text does.
    func rowEnd() -> some View { padding(.trailing, -Space.small) }
    /// For the buttons of a row that show while the pointer is over it. The keyboard shows the one it
    /// is on, and VoiceOver reads them always.
    func revealed(_ over: Bool) -> some View { environment(\.revealed, over) }
}

/// Draws no label of its own: a `SettingRow` names it, and VoiceOver reads the toggle's label.
struct SwitchControl: ToggleStyle {
    @Environment(\.accessibilityReduceMotion) private var reduce

    func makeBody(configuration: Configuration) -> some View {
        let on = configuration.isOn
        Button { configuration.isOn.toggle() } label: {
            Capsule().fill(on ? Onset.accent : Onset.toggleOff)
                .frame(width: LayoutSize.toggle.width, height: LayoutSize.toggle.height)
                .overlay { SurfaceEdge(shape: Capsule()) }
                .overlay(alignment: .leading) {
                    Circle().fill(Onset.onAccent)
                        .frame(width: LayoutSize.thumb, height: LayoutSize.thumb)
                        .offset(x: on ? LayoutSize.toggle.width - LayoutSize.thumb - Space.optical : Space.optical)
                }
                .animation(!reduce && Motion.mouse ? Motion.pointer : nil, value: on)
        }.buttonStyle(.bare).accessibilityRepresentation {
            Toggle(isOn: configuration.$isOn) { configuration.label }.toggleStyle(.switch)
        }
    }
}

/// One choice of a segmented control. `wide` shares the width with the others.
struct Segment: View {
    @Environment(\.isEnabled) private var enabled
    @Environment(\.previewInteraction) private var interaction
    @State private var hovered = false
    let title: String
    let active: Bool
    let highlight: Namespace.ID
    var wide = false
    let choose: () -> Void

    var body: some View {
        let over = enabled && (hovered || interaction == .hover)
        Button(action: choose) {
            Text(title).font(Type.control).lineLimit(1).fixedSize()
                .foregroundStyle(active || over ? Onset.text : Onset.secondary)
                .padding(.horizontal, wide ? Space.small : Space.gap)
                .frame(maxWidth: wide ? .infinity : nil, minHeight: LayoutSize.control - 2 * Space.optical)
                .background {
                    if active {
                        Capsule().fill(Onset.segment)
                            .matchedGeometryEffect(id: "selection", in: highlight)
                    }
                }
                .contentShape(Rectangle())
        }.buttonStyle(.bare).accessibilityAddTraits(active ? .isSelected : [])
            .environment(\.previewInteraction, active ? interaction : .normal)
            .onHover { hovered = $0 }
            .motion(hovered, curve: Motion.pointer)
    }
}

/// Two to four short choices. More than that is a `MenuButton`.
struct Segments<Item: Hashable & RawRepresentable>: View where Item.RawValue == String {
    @Namespace private var highlight
    let items: [Item]
    @Binding var selection: Item
    let label: String

    var body: some View {
        HStack(spacing: 0) {
            ForEach(items, id: \.self) { item in
                Segment(title: item.rawValue, active: item == selection, highlight: highlight) { selection = item }
            }
        }.padding(Space.optical).groove()
            .motion(selection)
            .accessibilityElement(children: .contain).accessibilityLabel(label)
    }
}

extension View {
    /// The groove a segmented control lies in.
    func groove() -> some View {
        background(Onset.groove, in: Capsule()).overlay { SurfaceEdge(shape: Capsule()) }
    }
}

/// A choice from a list, shown as a button with the chosen value. Put a `Picker` with
/// `.pickerStyle(.inline)` or buttons in `items`.
struct MenuButton<Items: View>: View {
    let label: String
    let value: String
    @ViewBuilder let items: () -> Items

    init(_ label: String, value: String, @ViewBuilder items: @escaping () -> Items) {
        self.label = label
        self.value = value
        self.items = items
    }

    var body: some View {
        // A menu builds a picker's rows as toggles, and the app's switch style draws no label.
        Menu(content: items) {
            HStack(spacing: Space.small) {
                Text(value).truncationMode(.tail)
                Image(systemName: "chevron.up.chevron.down").imageScale(.small).muted().accessibilityHidden(true)
            }
        }.menuStyle(.button).buttonStyle(.other).menuIndicator(.hidden).toggleStyle(.automatic)
            .help(value).accessibilityLabel(label).accessibilityValue(value)
    }
}

struct OnsetProgress: ProgressViewStyle {
    func makeBody(configuration: Configuration) -> some View {
        GeometryReader { geometry in
            Capsule().fill(Onset.toggleOff)
                .overlay(alignment: .leading) {
                    Capsule().fill(Onset.accent)
                        .overlay { BloodRise().clipShape(Capsule()) }
                        .frame(width: geometry.size.width * (configuration.fractionCompleted ?? 0))
                        .motion(configuration.fractionCompleted, curve: .linear(duration: DesignTokens.DurationSeconds.progress))
                }
        }.frame(height: LayoutSize.progress)
    }
}
