import AppKit
import InflectCore

/// Moves the window in front, with the permission for Accessibility that Onset has for pasting.
enum FrontWindow {
    /// The app may take a moment, and answers nothing while it is stuck.
    private nonisolated static let patience: Float = 1

    /// The last one that was moved, for "undo that".
    private nonisolated struct Before: @unchecked Sendable { let window: AXUIElement, app: String, frame: CGRect }
    private static var before: Before?

    static func arrange(_ to: FfiWindowPlace, of name: String, waits: Bool = false) async -> FfiArranged {
        if to == .back {
            guard let last = before else { return .noWindow }
            before = nil
            return await restore(last)
        }
        guard AXIsProcessTrusted(), let primary = NSScreen.screens.first else { return .noWindow }
        if waits { await comes(name) }
        guard let app = name.isEmpty ? NSWorkspace.shared.frontmostApplication : running(name) else {
            return name.isEmpty ? .noWindow : .notOpen(app: name.hasPrefix("/") ? URL(filePath: name).deletingPathExtension().lastPathComponent : name)
        }
        // The accessibility of macOS counts from the top of the first screen.
        let screens = NSScreen.screens.map { Screen(whole: flipped($0.frame, primary.frame.maxY), free: flipped($0.visibleFrame, primary.frame.maxY)) }
        if to == .nextScreen, screens.count < 2 { return .oneScreen }
        let (done, was) = await move(app.processIdentifier, app.localizedName ?? "", to, screens)
        if let was { before = was }
        return done
    }

    /// The one with this name, or the only one that has it as a part of its own: "Chrome" is Google Chrome.
    private static func running(_ name: String) -> NSRunningApplication? {
        let all = NSWorkspace.shared.runningApplications.filter { $0.activationPolicy == .regular }
        if name.hasPrefix("/") { return all.first { RunningApps.path($0) == name } }
        if let one = all.first(where: { $0.localizedName?.localizedCaseInsensitiveCompare(name) == .orderedSame }) { return one }
        let some = all.filter { $0.localizedName?.localizedCaseInsensitiveContains(name) == true }
        return some.count == 1 ? some[0] : nil
    }

    /// An app that was just opened shows its window after a moment, a large one after some seconds.
    private static func comes(_ path: String) async {
        for _ in 0..<40 {
            if let app = running(path), app.isFinishedLaunching, await hasWindow(app.processIdentifier) { return }
            try? await Task.sleep(for: .milliseconds(200))
        }
    }

    @concurrent private nonisolated static func hasWindow(_ pid: pid_t) async -> Bool { window(of: pid) != nil }

    private nonisolated static func window(of pid: pid_t) -> AXUIElement? {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, patience)
        guard let window = element(app, kAXFocusedWindowAttribute) ?? element(app, kAXMainWindowAttribute) else { return nil }
        AXUIElementSetMessagingTimeout(window, patience)
        return window
    }

    /// Puts the window in front of this app into the Dock.
    @concurrent nonisolated static func minimize(_ pid: pid_t) async -> Bool {
        guard AXIsProcessTrusted(), let window = window(of: pid) else { return false }
        return AXUIElementSetAttributeValue(window, kAXMinimizedAttribute as CFString, kCFBooleanTrue) == .success
    }

    nonisolated struct Screen: Sendable { let whole: CGRect, free: CGRect }

    private static func flipped(_ frame: CGRect, _ top: CGFloat) -> CGRect { CGRect(x: frame.minX, y: top - frame.maxY, width: frame.width, height: frame.height) }

    /// Where a window that is at `now` goes on `free`, which counts from the top.
    nonisolated static func frame(_ to: FfiWindowPlace, _ now: CGRect, on free: CGRect) -> CGRect {
        let half = CGSize(width: (free.width / 2).rounded(.down), height: (free.height / 2).rounded(.down))
        func at(_ right: Bool, _ low: Bool, _ size: CGSize) -> CGRect {
            CGRect(origin: CGPoint(x: right ? free.maxX - size.width : free.minX, y: low ? free.maxY - size.height : free.minY), size: size)
        }
        switch to {
        case .center, .nextScreen: return around(CGPoint(x: free.midX, y: free.midY), fitting(now.size, in: free), on: free)
        case .left: return at(false, false, CGSize(width: half.width, height: free.height))
        case .right: return at(true, false, CGSize(width: half.width, height: free.height))
        case .top: return at(false, false, CGSize(width: free.width, height: half.height))
        case .bottom: return at(false, true, CGSize(width: free.width, height: half.height))
        case .topLeft: return at(false, false, half)
        case .topRight: return at(true, false, half)
        case .bottomLeft: return at(false, true, half)
        case .bottomRight: return at(true, true, half)
        case .full: return free
        case .back: return now
        case let .ratio(wide, high):
            let shape = CGFloat(wide) / CGFloat(max(high, 1))
            // As wide as it is, and less where the screen is not high enough for that.
            let width = min(now.width, free.width, free.height * shape)
            return around(CGPoint(x: now.midX, y: now.midY), CGSize(width: width.rounded(), height: (width / shape).rounded()), on: free)
        case let .size(wide, high):
            return around(CGPoint(x: now.midX, y: now.midY), fitting(CGSize(width: CGFloat(wide), height: CGFloat(high)), in: free), on: free)
        case .scale(let percent):
            let part = min(CGFloat(percent) / 100, free.width / max(now.width, 1), free.height / max(now.height, 1))
            // One that fills the screen in one direction can still grow in the other.
            let wanted = CGSize(width: now.width * CGFloat(percent) / 100, height: now.height * CGFloat(percent) / 100)
            let size = percent > 100 && part <= 1 ? fitting(wanted, in: free) : CGSize(width: now.width * part, height: now.height * part)
            return around(CGPoint(x: now.midX, y: now.midY), CGSize(width: size.width.rounded(), height: size.height.rounded()), on: free)
        }
    }

    private nonisolated static func fitting(_ size: CGSize, in free: CGRect) -> CGSize { CGSize(width: min(size.width, free.width), height: min(size.height, free.height)) }

    /// Around this point, and moved as far as it takes to be all on the screen.
    private nonisolated static func around(_ middle: CGPoint, _ size: CGSize, on free: CGRect) -> CGRect {
        CGRect(x: min(max(middle.x - size.width / 2, free.minX), free.maxX - size.width).rounded(), y: min(max(middle.y - size.height / 2, free.minY), free.maxY - size.height).rounded(),
               width: size.width, height: size.height)
    }

    @concurrent private nonisolated static func restore(_ last: Before) async -> FfiArranged {
        put(last.window, at: last.frame)
        guard let came = frame(of: last.window) else { return .noWindow }
        return done(.back, last.app, came)
    }

    private nonisolated static func done(_ to: FfiWindowPlace, _ app: String, _ frame: CGRect) -> FfiArranged {
        .done(to: to, app: app, wide: UInt64(max(0, frame.width.rounded())), high: UInt64(max(0, frame.height.rounded())))
    }

    /// A window that is too large for its new place is held back by the edge, so its size is set first and last.
    private nonisolated static func put(_ window: AXUIElement, at frame: CGRect) {
        // Some apps answer a size with another one, also when it is the one they have.
        let resizes = Self.frame(of: window)?.size != frame.size
        if resizes { set(window, size: frame.size) }
        set(window, origin: frame.origin)
        if resizes { set(window, size: frame.size) }
    }

    @concurrent private nonisolated static func move(_ pid: pid_t, _ name: String, _ to: FfiWindowPlace, _ screens: [Screen]) async -> (FfiArranged, Before?) {
        guard let window = window(of: pid), let now = frame(of: window) else { return (.noWindow, nil) }
        var full: CFTypeRef?
        if AXUIElementCopyAttributeValue(window, "AXFullScreen" as CFString, &full) == .success, full as? Bool == true { return (.noWindow, nil) }
        let here = screens.firstIndex { $0.whole.contains(CGPoint(x: now.midX, y: now.midY)) } ?? 0
        let screen = screens[to == .nextScreen ? (here + 1) % screens.count : here]
        let wanted = frame(to, now, on: screen.free)
        put(window, at: wanted)
        guard var came = frame(of: window) else { return (.failed(app: name), nil) }
        // Some have a smallest size, or only some sizes. Those are put where they belong with that.
        if came.size != wanted.size {
            let isLow = [.bottom, .bottomLeft, .bottomRight].contains(to), isRight = [.right, .topRight, .bottomRight].contains(to)
            var origin = CGPoint(x: isRight ? screen.free.maxX - came.width : wanted.minX, y: isLow ? screen.free.maxY - came.height : wanted.minY)
            if to == .center || to == .nextScreen { origin = frame(to, came, on: screen.free).origin }
            set(window, origin: origin)
            came = frame(of: window) ?? came
        }
        guard came != now || came == wanted else { return (.failed(app: name), nil) }
        // A smallest size can stand in the way of a shape, and then it is not what was asked for.
        if case .ratio = to, abs(came.width / max(came.height, 1) - wanted.width / max(wanted.height, 1)) > 0.05 {
            put(window, at: now)
            return (.failed(app: name), nil)
        }
        return (done(to, name, came), Before(window: window, app: name, frame: now))
    }

    private nonisolated static func element(_ of: AXUIElement, _ name: String) -> AXUIElement? {
        var found: CFTypeRef?
        guard AXUIElementCopyAttributeValue(of, name as CFString, &found) == .success, let found, CFGetTypeID(found) == AXUIElementGetTypeID() else { return nil }
        return (found as! AXUIElement)
    }

    private nonisolated static func frame(of window: AXUIElement) -> CGRect? {
        var (position, size): (CFTypeRef?, CFTypeRef?) = (nil, nil)
        var (origin, extent) = (CGPoint.zero, CGSize.zero)
        guard AXUIElementCopyAttributeValue(window, kAXPositionAttribute as CFString, &position) == .success,
              AXUIElementCopyAttributeValue(window, kAXSizeAttribute as CFString, &size) == .success,
              let position, let size, CFGetTypeID(position) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID(),
              AXValueGetValue(position as! AXValue, .cgPoint, &origin), AXValueGetValue(size as! AXValue, .cgSize, &extent) else { return nil }
        return CGRect(origin: origin, size: extent)
    }

    private nonisolated static func set(_ window: AXUIElement, origin: CGPoint) {
        var origin = origin
        if let value = AXValueCreate(.cgPoint, &origin) { AXUIElementSetAttributeValue(window, kAXPositionAttribute as CFString, value) }
    }

    private nonisolated static func set(_ window: AXUIElement, size: CGSize) {
        var size = size
        if let value = AXValueCreate(.cgSize, &size) { AXUIElementSetAttributeValue(window, kAXSizeAttribute as CFString, value) }
    }
}
