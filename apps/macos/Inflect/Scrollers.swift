import SwiftUI

extension EnvironmentValues {
    /// Empty space beside the page, which its scroll bar uses.
    @Entry var pageMargin = Space.menu
}

extension View {
    /// For every ScrollView. `margin` is empty space the parent leaves at the right: in a sheet say how
    /// much, on a page it is the page margin.
    func scrollerInMargin(_ margin: CGFloat? = nil) -> some View { modifier(ScrollerInMargin(fixed: margin)) }
}

/// Draws the scroll bar in the empty margin beside the page, not over the controls at its right
/// edge. The content keeps its place with both kinds of scroll bar, and with none.
private struct ScrollerInMargin: ViewModifier {
    @Environment(\.pageMargin) private var pageMargin
    let fixed: CGFloat?
    @State private var taken: CGFloat = 0
    private var margin: CGFloat { fixed ?? pageMargin }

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
