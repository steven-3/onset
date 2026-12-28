import SwiftUI

typealias GlassToken = DesignTokens.MacGlass

extension EnvironmentValues {
    /// The scenario renderer puts the desktop inside its one reusable window.
    @Entry var desktopInWindow = false
}

private struct DesktopMaterial: NSViewRepresentable {
    @Environment(\.desktopInWindow) private var within

    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = .sidebar
        view.blendingMode = within ? .withinWindow : .behindWindow
        view.state = .active
        return view
    }

    func updateNSView(_ view: NSVisualEffectView, context: Context) {}
}

/// Only the part outside the sidebar gets the stronger page tint.
private struct PageTint: Shape {
    let rail: CGFloat
    let inset: CGFloat
    let radius: CGFloat

    nonisolated func path(in rect: CGRect) -> Path {
        var path = Path(rect)
        let side = CGRect(origin: rect.origin, size: CGSize(width: rail, height: rect.height))
        path.addRoundedRect(in: side.insetBy(dx: inset, dy: inset),
                            cornerSize: CGSize(width: radius, height: radius),
                            style: .continuous)
        return path
    }
}

struct WindowGlass: View {
    @Environment(\.accessibilityReduceTransparency) private var solid
    var rail: CGFloat?

    var body: some View {
        ZStack {
            if solid {
                Onset.canvas
            } else {
                // Clear glass already samples the desktop. A second sidebar material
                // beneath it would tint the picture twice and flatten every colour.
                if #available(macOS 26, *) {
                    Color.clear.glassEffect(.clear, in: .rect(cornerRadius: Radius.window))
                } else {
                    DesktopMaterial()
                }
                if let rail {
                    // Overlap the rim by one point so fractional window positions never
                    // expose an untinted seam between the two surfaces.
                    PageTint(rail: rail, inset: GlassToken.inset + Space.hairline, radius: GlassToken.sidebarRadius)
                        .fill(Onset.pageTint, style: FillStyle(eoFill: true))
                } else {
                    Onset.pageTint
                }
            }
        }.allowsHitTesting(false).accessibilityHidden(true)
    }
}

enum GlassPart {
    case sidebar, popover, sheet, search

    var tint: Color {
        switch self {
        case .sidebar: Onset.sidebarTint
        case .popover: Onset.popoverTint
        case .sheet: Onset.pageTint
        case .search: Onset.button
        }
    }

    var opaque: Color {
        switch self {
        case .sidebar: Onset.rail
        case .popover, .sheet: Onset.canvas
        case .search: Onset.inset
        }
    }
}

private struct GlassBackground<S: InsettableShape>: View {
    @Environment(\.accessibilityReduceTransparency) private var solid
    let part: GlassPart
    let shape: S

    var body: some View {
        ZStack {
            if solid {
                shape.fill(part.opaque)
            } else {
                if #available(macOS 26, *) {
                    Color.clear.glassEffect(part == .search ? .regular : .clear, in: shape).clipShape(shape)
                } else if part == .sheet || part == .popover {
                    DesktopMaterial().clipShape(shape)
                }
                shape.fill(part.tint)
            }
            SurfaceEdge(shape: shape, color: part == .search ? Onset.rule : Onset.rim)
        }.allowsHitTesting(false).accessibilityHidden(true)
    }
}

struct SurfaceEdge<S: InsettableShape>: View {
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.accessibilityReduceTransparency) private var solid
    let shape: S
    var color: Color = .clear

    var body: some View {
        let strong = contrast == .increased
        shape.strokeBorder(strong ? Onset.secondary : solid ? Onset.edge : color,
                           lineWidth: strong ? Space.hairline : GlassToken.line)
            .allowsHitTesting(false).accessibilityHidden(true)
    }
}

extension View {
    func glass(_ part: GlassPart, in shape: some InsettableShape) -> some View {
        background { GlassBackground(part: part, shape: shape) }
    }
}
