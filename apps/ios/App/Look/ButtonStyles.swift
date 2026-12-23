import SwiftUI

/// The buttons of design/DESIGN.md, drawn by the system in Onset’s colours. The system also brings
/// their size, Dynamic Type, the pressed and disabled look, and Increase Contrast.

/// The one main button of a page, on glass and as wide as it may be.
struct MainButtonStyle: PrimitiveButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button(role: configuration.role, action: configuration.trigger) {
            configuration.label.fontWeight(.semibold).foregroundStyle(Palette.onAction)
        }
        .buttonStyle(.glassProminent)
        .buttonBorderShape(.capsule)
        .buttonSizing(.flexible)
        .controlSize(.large)
        .tint(Palette.action)
    }
}

/// A button in a row, on a card or on a bar, where glass has no place. With large text it takes the
/// whole width, so that buttons stand under each other.
struct RowButtonStyle: PrimitiveButtonStyle {
    let isMain: Bool
    @Environment(\.dynamicTypeSize) private var typeSize

    func makeBody(configuration: Configuration) -> some View {
        let button = Button(role: configuration.role, action: configuration.trigger) {
            configuration.label
                .labelStyle(CloseLabel())
                .font(.button)
                .foregroundStyle(isMain ? Palette.onAction : Palette.text)
        }
        Group {
            if isMain {
                button.buttonStyle(.borderedProminent).tint(Palette.action)
            } else {
                button.buttonStyle(.bordered).tint(Palette.muted)
            }
        }
        .buttonBorderShape(.capsule)
        // An empty page would make it smaller than a finger likes.
        .controlSize(.regular)
        .buttonSizing(typeSize.isAccessibilitySize ? .flexible : .fitted)
    }
}

/// In a list the system keeps a column free for symbols, also inside buttons.
private struct CloseLabel: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: Tokens.Space.tight) {
            configuration.icon
            configuration.title
        }
    }
}

/// The quieter way on, under a main button: text only.
struct QuietButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        PressStyle().makeBody(configuration: configuration)
            .foregroundStyle(Palette.secondary)
            .frame(minHeight: Tokens.Size.touch)
            .contentShape(.rect)
    }
}

/// A round button with a symbol that floats over the page, like those of a navigation bar.
struct FloatingButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .labelStyle(.iconOnly)
            .font(.title3.weight(.medium))
            .foregroundStyle(Palette.text)
            // As large as those, whatever the text size.
            .dynamicTypeSize(.large)
            .frame(width: Tokens.Size.touch, height: Tokens.Size.touch)
            .contentShape(.circle)
            .glassEffect(.regular.interactive(), in: .circle)
            .accessibilityShowsLargeContentViewer { configuration.label }
    }
}

extension PrimitiveButtonStyle where Self == MainButtonStyle {
    static var main: MainButtonStyle { MainButtonStyle() }
}

extension PrimitiveButtonStyle where Self == RowButtonStyle {
    static var mainInRow: RowButtonStyle { RowButtonStyle(isMain: true) }
    static var inRow: RowButtonStyle { RowButtonStyle(isMain: false) }
}

extension ButtonStyle where Self == QuietButtonStyle {
    static var quiet: QuietButtonStyle { QuietButtonStyle() }
}

extension ButtonStyle where Self == FloatingButtonStyle {
    static var floating: FloatingButtonStyle { FloatingButtonStyle() }
}
