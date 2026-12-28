import AppKit

final class FloatingPanel: NSPanel {
    private let interactive: Bool
    override var canBecomeKey: Bool { interactive || (contentView as? PillView)?.editing == true }
    override var canBecomeMain: Bool { false }
    private var bar: PillView? { contentView as? PillView }

    override func resignKey() {
        super.resignKey()
        #if BEHAVIOR
        asked = false
        #endif
        bar?.keyboardLeft()
    }

    /// Gives the keyboard back to the app in front. macOS takes it from a key window only when that leaves the
    /// screen, so it does, and is back before anything is drawn.
    func letGoOfKeyboard() {
        guard isKeyWindow else { return }
        orderOut(nil)
        orderFrontRegardless()
    }

    #if BEHAVIOR
    /// A Mac that is locked, as a build Mac is, gives no window the keyboard. The check goes by who asked for it.
    private var asked = false
    override var isKeyWindow: Bool { super.isKeyWindow || asked }
    override func makeKey() {
        asked = canBecomeKey
        super.makeKey()
    }
    override func orderOut(_ sender: Any?) {
        let hadIt = asked
        super.orderOut(sender)
        if hadIt, asked { resignKey() }
    }
    #endif

    // MARK: The keys of an Edit menu

    /// What Cut, Copy and Paste use. Only a check has another one.
    static var clipboard = NSPasteboard.general

    /// This process has no menu bar, which would do this for a field. A paste of a dictation is Command-V too.
    private lazy var keys: NSMenu = {
        let menu = NSMenu()
        menu.autoenablesItems = false
        for (key, modifiers, action) in [
            ("v", .command, #selector(pasteText)), ("c", .command, #selector(copyText)), ("x", .command, #selector(cutText)),
            ("a", .command, #selector(selectText)), ("z", .command, #selector(undoText)), ("Z", [.command, .shift], #selector(redoText)),
        ] as [(String, NSEvent.ModifierFlags, Selector)] {
            let item = NSMenuItem(title: key, action: action, keyEquivalent: key)
            item.keyEquivalentModifierMask = modifiers
            item.target = self
            menu.addItem(item)
        }
        return menu
    }()

    private var text: NSTextView? { bar?.editing == true ? firstResponder as? NSTextView : nil }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        super.performKeyEquivalent(with: event) || (text != nil && keys.performKeyEquivalent(with: event))
    }

    private func put(_ words: String) {
        guard let text, text.isEditable else { return }
        // One step for Undo, apart from what was typed around it.
        text.breakUndoCoalescing()
        text.insertText(text.isFieldEditor ? RecordingPill.preview(words) : words, replacementRange: text.selectedRange())
        text.breakUndoCoalescing()
    }

    @objc private func pasteText() { if let words = Self.clipboard.string(forType: .string) { put(words) } }
    @objc private func copyText() {
        guard let text, text.selectedRange().length > 0 else { return }
        Self.clipboard.clearContents()
        Self.clipboard.setString((text.string as NSString).substring(with: text.selectedRange()), forType: .string)
    }
    @objc private func cutText() {
        guard let text, text.selectedRange().length > 0 else { return }
        copyText()
        put("")
    }
    @objc private func selectText() { text?.selectAll(nil) }
    @objc private func undoText() { text?.undoManager?.undo() }
    @objc private func redoText() { text?.undoManager?.redo() }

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
