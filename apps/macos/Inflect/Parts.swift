import SwiftUI

extension View {
    /// The look of a card, for a stack that builds its own rows, such as a lazy one.
    func card() -> some View {
        let shape = RoundedRectangle(cornerRadius: Radius.card)
        return frame(maxWidth: .infinity, alignment: .leading)
            .background { CardFill() }.clipShape(shape)
            .overlay { SurfaceEdge(shape: shape, color: Onset.rim) }
    }
    /// The space around the content of a row in a card.
    func cardRow() -> some View {
        padding(.horizontal, Space.row).padding(.vertical, Space.card).frame(maxWidth: .infinity, alignment: .leading)
    }
    func groupName() -> some View {
        font(Type.body.weight(DesignTokens.TypeWeight.semibold)).foregroundStyle(Onset.secondary)
            .padding(.vertical, Space.hairline)
            .accessibilityAddTraits(.isHeader)
    }
    /// A pill beside the name of a row, which keeps the height of the name.
    func besideName() -> some View { padding(.vertical, -Space.unit) }
    /// A word about a row, such as Learned or Nightly.
    func pill() -> some View {
        font(Type.control).foregroundStyle(Onset.secondary).lineLimit(1).fixedSize()
            .padding(.horizontal, Space.small).frame(height: LayoutSize.badge)
            .background(Onset.button, in: Capsule())
    }
}

private struct CardFill: View {
    @Environment(\.accessibilityReduceTransparency) private var solid
    var body: some View { solid ? Onset.panel : Onset.card }
}

/// Rows of one kind. Put `Rule()` between them. Never a card in a card.
struct Card<Rows: View>: View {
    @ViewBuilder let rows: () -> Rows
    var body: some View { VStack(alignment: .leading, spacing: 0, content: rows).card() }
}

/// A card with its name above, and a line about the group when the name alone is not enough. Groups on
/// a page stand `Space.section` apart.
struct CardGroup<Rows: View>: View {
    let name: String
    let about: String?
    @ViewBuilder let rows: () -> Rows

    init(_ name: String, about: String? = nil, @ViewBuilder rows: @escaping () -> Rows) {
        self.name = name
        self.about = about
        self.rows = rows
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.small) {
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(name).groupName()
                if let about { Text(about).font(Type.body).muted().fixedSize(horizontal: false, vertical: true) }
            }.padding(.leading, Space.unit)
            Card(rows: rows)
        }
    }
}

struct Rule: View {
    @Environment(\.colorSchemeContrast) private var contrast
    var inset = Space.row
    var body: some View {
        let strong = contrast == .increased
        (strong ? Onset.secondary : Onset.rule).frame(height: strong ? Space.hairline : GlassToken.line)
            .padding(.leading, inset).accessibilityHidden(true)
    }
}

/// A label, a help line only when the label alone is not enough, and one control. Give the control the
/// accessibility identifier of its setting.
struct SettingRow<Control: View>: View {
    let label: String
    let help: String?
    @ViewBuilder let control: () -> Control

    init(_ label: String, help: String? = nil, @ViewBuilder control: @escaping () -> Control) {
        self.label = label
        self.help = help
        self.control = control
    }

    var body: some View {
        HStack(spacing: Space.inset) {
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(label).font(Type.label)
                if let help { Text(help).font(Type.body).muted() }
            }.fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: Space.small)
            control().labelsHidden()
        }.padding(.horizontal, Space.row).padding(.vertical, Space.inset)
            .frame(maxWidth: .infinity, minHeight: help == nil ? LayoutSize.settingRow : LayoutSize.settingRowHelp)
    }
}

/// Something to know, at the top of a page: a symbol, one sentence, one button, and a cross when it can
/// wait. `more` stands below, such as the progress of a download.
struct Notice<Action: View, More: View>: View {
    let symbol: String
    let text: String
    var detail: String?
    var tint = Onset.secondary
    var dismiss: (name: String, act: () -> Void)?
    @ViewBuilder let action: () -> Action
    @ViewBuilder let more: () -> More

    init(_ symbol: String, _ text: String, detail: String? = nil, tint: Color = Onset.secondary, dismiss: (name: String, act: () -> Void)? = nil,
         @ViewBuilder action: @escaping () -> Action, @ViewBuilder more: @escaping () -> More = { EmptyView() }) {
        self.symbol = symbol
        self.text = text
        self.detail = detail
        self.tint = tint
        self.dismiss = dismiss
        self.action = action
        self.more = more
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.inset) {
            HStack(spacing: Space.small) {
                HStack(alignment: .firstTextBaseline, spacing: Space.inset) {
                    Image(systemName: symbol).font(Type.label).foregroundStyle(tint).frame(width: Space.menu)
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: Space.optical) {
                        Text(text).font(detail == nil ? Type.body : Type.label.weight(DesignTokens.TypeWeight.medium))
                        if let detail { Text(detail).font(Type.body).muted() }
                    }.fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading)
                }
                action().fixedSize()
                if let dismiss {
                    Button(dismiss.name, systemImage: "xmark", action: dismiss.act).buttonStyle(.icon).help(dismiss.name).rowEnd()
                }
            }
            more()
        }.padding(.horizontal, Space.row).padding(.vertical, Space.inset).frame(minHeight: LayoutSize.settingRow).card()
    }
}

struct PageHeader<Trailing: View>: View {
    let title: String
    @ViewBuilder let trailing: () -> Trailing

    init(_ title: String, @ViewBuilder trailing: @escaping () -> Trailing = { EmptyView() }) {
        self.title = title
        self.trailing = trailing
    }

    var body: some View {
        HStack(spacing: Space.inset) {
            Text(title).font(Type.page).tracking(DesignTokens.TypeSize.trackingPage * TypeSize.page).lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer()
            trailing()
        }.padding(.top, Space.row).frame(height: LayoutSize.header)
    }
}

/// What fills a page with nothing on it yet. At most one button.
struct EmptyPage<Footer: View>: View {
    let symbol: String
    let title: String
    let message: String
    @ViewBuilder let footer: () -> Footer
    var body: some View {
        VStack(spacing: Space.small) {
            Image(systemName: symbol).font(Font.system(size: TypeSize.page)).foregroundStyle(Onset.onAction)
                .frame(width: GlassToken.moonEmpty, height: GlassToken.moonEmpty)
                .background { FullMoon() }.accessibilityHidden(true)
                .padding(.bottom, Space.small)
            Text(title).font(Type.entry.weight(DesignTokens.TypeWeight.medium))
            Text(message).font(Type.body).muted().multilineTextAlignment(.center)
                .frame(width: LayoutSize.empty)
            footer().padding(.top, Space.small)
        }.padding(.bottom, LayoutSize.header).frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// A title, the content, and a row of buttons with the main one last.
struct SheetPage<Content: View, Buttons: View>: View {
    let title: String
    @ViewBuilder let content: () -> Content
    @ViewBuilder let buttons: () -> Buttons

    init(_ title: String, @ViewBuilder content: @escaping () -> Content,
         @ViewBuilder buttons: @escaping () -> Buttons) {
        self.title = title
        self.content = content
        self.buttons = buttons
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.row) {
            Text(title).font(Type.section).lineLimit(2).help(title).accessibilityAddTraits(.isHeader)
            content()
            HStack(spacing: Space.small, content: buttons).padding(.top, Space.small)
        }.padding(Space.section).frame(width: LayoutSize.sheet, alignment: .leading)
            .glass(.sheet, in: .rect(cornerRadius: Radius.window))
            .presentationBackground(.clear)
    }
}

/// The icon of an app from the system, or a plain one when the app is unknown or gone.
struct AppIcon: View {
    let bundleId: String?
    /// Drawn while the app is not on this Mac, on a tile like that of an app.
    var symbol: String?
    var size = LayoutSize.appIcon

    private static var icons: [String: NSImage] = [:]
    private static func icon(_ id: String) -> NSImage? {
        if let icon = icons[id] { return icon }
        guard let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: id) else { return nil }
        let icon = NSWorkspace.shared.icon(forFile: app.path)
        icons[id] = icon
        return icon
    }

    var body: some View {
        Group {
            if let bundleId, let icon = Self.icon(bundleId) {
                Image(nsImage: icon).resizable()
            } else if let symbol {
                RoundedRectangle(cornerRadius: size * 0.22).fill(Onset.secondary)
                    .overlay(Image(systemName: symbol).resizable().scaledToFit().fontWeight(.semibold).foregroundStyle(Onset.panel).padding(size * 0.2))
                    // An icon of macOS has this much air around it.
                    .padding(size * 0.1)
            } else {
                RoundedRectangle(cornerRadius: Radius.control).fill(Onset.hover)
                    .overlay(Image(systemName: "macwindow").font(Type.label).muted())
                    .padding(Space.bar)
            }
        }.frame(width: size, height: size).accessibilityHidden(true)
    }
}

/// A state. Always beside its word.
struct StatusDot: View {
    let color: Color
    var body: some View {
        Circle().fill(color).frame(width: LayoutSize.dot, height: LayoutSize.dot).accessibilityHidden(true)
    }
}

struct Brand: View {
    var size: CGFloat = TypeSize.page
    var body: some View {
        Onset.text.frame(width: size, height: size)
            .mask(Image(nsImage: NSImage(named: "Mark")!).resizable()).accessibilityHidden(true)
    }
}

/// A moon that carries something white. It is as deep a red in a light window, on its night side too.
struct FullMoon: View {
    var body: some View {
        Circle().fill(Color(nsColor: Ink.color(GlassToken.moonShade)))
            .overlay { BloodDots(shape: .full) }.environment(\.colorScheme, .dark)
    }
}

/// The logo in front of its moon, as on the app icon.
struct MoonLogo: View {
    var size: CGFloat = GlassToken.moonLogo
    var body: some View {
        Brand(size: size * 0.46)
            .shadow(color: .black.opacity(DesignTokens.Motion.scrimOpacity), radius: Space.unit)
            .frame(width: size, height: size)
            .background { FullMoon() }.environment(\.colorScheme, .dark)
    }
}

struct Keycap: View {
    let text: String
    var body: some View {
        Text(text).font(Font(Type.key)).fixedSize().padding(.horizontal, Space.small)
            .frame(minWidth: LayoutSize.control, minHeight: LayoutSize.keyHeight)
            .background(Onset.button, in: .rect(cornerRadius: Radius.control))
            .overlay { SurfaceEdge(shape: RoundedRectangle(cornerRadius: Radius.control), color: Onset.rule) }
    }
}
