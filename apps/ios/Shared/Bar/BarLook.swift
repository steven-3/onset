import SwiftUI

extension View {
    /// The two-finger double tap of VoiceOver.
    func onMagicTap(_ action: @escaping () -> Void) -> some View {
        #if os(iOS)
        accessibilityAction(.magicTap, action)
        #else
        self
        #endif
    }

    /// Makes a control easier to hit than it looks, without moving anything.
    func touchArea(_ horizontal: CGFloat, _ vertical: CGFloat) -> some View {
        padding(.horizontal, horizontal).padding(.vertical, vertical)
            .contentShape(Rectangle())
            .padding(.horizontal, -horizontal).padding(.vertical, -vertical)
    }

    /// The bar’s text stops growing at some size. Whoever needs it larger holds the button.
    func largeContent(_ title: String, symbol: String) -> some View {
        accessibilityShowsLargeContentViewer { Label(title, systemImage: symbol) }
    }
}
