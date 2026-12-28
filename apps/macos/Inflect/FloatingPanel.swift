import AppKit

final class FloatingPanel: NSPanel {
    private let interactive: Bool
    override var canBecomeKey: Bool { interactive || (contentView as? PillView)?.editing == true }
    override var canBecomeMain: Bool { false }

    var menuFrame: CGRect? {
        didSet {
            // A popup can open or close between takes. Pay for the resize now,
            // while the panel is hidden, before the next shortcut.
            if !isVisible, let display = Self.focusedScreen() {
                setContentSize(ScreenLayout(display).barFrame(avoiding: menuFrame).size)
            }
        }
    }
    init(interactive: Bool = false) {
        self.interactive = interactive
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        level = .floating
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        animationBehavior = .none
    }

    /// The screen it is on, or the one it would open on.
    func currentScreen() -> NSScreen? { isVisible ? screen : Self.focusedScreen() }

    func show(_ view: NSView, size: NSSize, on chosen: NSScreen? = nil) {
        guard let display = chosen ?? currentScreen() else { return }
        let frame = display.visibleFrame
        // The resident recording bar is already attached and drawn before the first shortcut.
        if contentView !== view {
            view.wantsLayer = true
            view.frame = NSRect(origin: .zero, size: size)
            contentView = view
        }
        let target: CGRect
        if let bar = view as? PillView {
            var frame = ScreenLayout(display).barFrame(avoiding: menuFrame, width: bar.notch == nil ? 0 : size.width - 2 * NotchLayout.flare,
                                                       height: size.height)
            let attached = bar.notch != nil || bar.state.buddy != nil
            if bar.state.buddy != nil, bar.notch == nil {
                frame.origin.y = display.frame.maxY - frame.height
            }
            target = frame
            // Around the notch it is a part of the edge of the screen: over the menu bar, without a shadow.
            level = attached ? NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1) : .floating
            hasShadow = !attached
        } else {
            target = NSRect(x: round(frame.midX - size.width / 2), y: frame.minY + Space.large,
                            width: size.width, height: size.height)
        }
        // Focus may have moved to a different display since the popup changed.
        if !isVisible, view is PillView, self.frame.size != target.size {
            setFrameOrigin(CGPoint(x: target.midX - self.frame.width / 2, y: target.minY))
            orderFrontRegardless()
            setFrame(target, display: true)
        } else {
            setFrame(target, display: true)
            orderFrontRegardless()
        }
        displayIfNeeded()
        CATransaction.flush()
    }

    func hide() {
        orderOut(nil)
        if interactive { contentView = nil }
    }

    static func focusedScreen() -> NSScreen? {
        let screens = NSScreen.screens
        let fallback = NSScreen.main ?? screens.first
        guard screens.count > 1, AXIsProcessTrusted(),
              let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier,
              let primary = screens.first else { return fallback }
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, 0.04)
        var reference: CFTypeRef?
        guard AXUIElementCopyAttributeValue(app, kAXFocusedWindowAttribute as CFString, &reference) == .success,
              let reference, CFGetTypeID(reference) == AXUIElementGetTypeID() else { return fallback }
        let focused = reference as! AXUIElement
        var position: CFTypeRef?
        var size: CFTypeRef?
        var origin = CGPoint.zero
        var extent = CGSize.zero
        guard AXUIElementCopyAttributeValue(focused, kAXPositionAttribute as CFString, &position) == .success,
              AXUIElementCopyAttributeValue(focused, kAXSizeAttribute as CFString, &size) == .success,
              let position, let size, CFGetTypeID(position) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID(),
              AXValueGetValue(position as! AXValue, .cgPoint, &origin),
              AXValueGetValue(size as! AXValue, .cgSize, &extent) else { return fallback }
        let center = CGPoint(x: origin.x + extent.width / 2, y: primary.frame.maxY - origin.y - extent.height / 2)
        return screens.first { $0.frame.contains(center) } ?? fallback
    }
}
