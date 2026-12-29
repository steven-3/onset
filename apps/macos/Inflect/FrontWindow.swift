import AppKit
import InflectCore

/// Moves the window in front, with the permission for Accessibility that Onset has for pasting.
enum FrontWindow {
    /// The app may take a moment, and answers nothing while it is stuck.
    private nonisolated static let patience: Float = 1

    @MainActor static func arrange(_ to: FfiWindowPlace) async -> FfiArranged {
        guard AXIsProcessTrusted(), let app = NSWorkspace.shared.frontmostApplication, let primary = NSScreen.screens.first else { return .noWindow }
        // The accessibility of macOS counts from the top of the first screen.
        let screens = NSScreen.screens.map { (whole: flipped($0.frame, primary.frame.maxY), free: flipped($0.visibleFrame, primary.frame.maxY)) }
        return await move(app.processIdentifier, app.localizedName ?? "", to, screens)
    }

    private static func flipped(_ frame: CGRect, _ top: CGFloat) -> CGRect { CGRect(x: frame.minX, y: top - frame.maxY, width: frame.width, height: frame.height) }

    /// Where a window of this size goes on `free`, which counts from the top.
    nonisolated static func frame(_ to: FfiWindowPlace, _ size: CGSize, on free: CGRect) -> CGRect {
        let (halfWidth, halfHeight) = ((free.width / 2).rounded(.down), (free.height / 2).rounded(.down))
        switch to {
        case .center:
            let kept = CGSize(width: min(size.width, free.width), height: min(size.height, free.height))
            return CGRect(origin: CGPoint(x: (free.midX - kept.width / 2).rounded(), y: (free.midY - kept.height / 2).rounded()), size: kept)
        case .left: return CGRect(x: free.minX, y: free.minY, width: halfWidth, height: free.height)
        case .right: return CGRect(x: free.maxX - halfWidth, y: free.minY, width: halfWidth, height: free.height)
        case .top: return CGRect(x: free.minX, y: free.minY, width: free.width, height: halfHeight)
        case .bottom: return CGRect(x: free.minX, y: free.maxY - halfHeight, width: free.width, height: halfHeight)
        case .full: return free
        }
    }

    @concurrent private nonisolated static func move(_ pid: pid_t, _ name: String, _ to: FfiWindowPlace, _ screens: [(whole: CGRect, free: CGRect)]) async -> FfiArranged {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, patience)
        guard let window = element(app, kAXFocusedWindowAttribute) ?? element(app, kAXMainWindowAttribute), let now = frame(of: window) else { return .noWindow }
        AXUIElementSetMessagingTimeout(window, patience)
        var full: CFTypeRef?
        if AXUIElementCopyAttributeValue(window, "AXFullScreen" as CFString, &full) == .success, full as? Bool == true { return .noWindow }
        let middle = CGPoint(x: now.midX, y: now.midY)
        guard let screen = screens.first(where: { $0.whole.contains(middle) }) ?? screens.first else { return .noWindow }
        let wanted = frame(to, now.size, on: screen.free)
        // A window that is too large for its new place is held back by the edge, so its size goes first and last.
        set(window, size: wanted.size)
        set(window, origin: wanted.origin)
        set(window, size: wanted.size)
        guard var came = frame(of: window) else { return .failed(app: name) }
        // Some have a smallest size, or only some sizes, and are put where they belong with that.
        if to == .center || to == .right || to == .bottom, came.size != wanted.size {
            let origin = switch to {
            case .right: CGPoint(x: screen.free.maxX - came.width, y: wanted.minY)
            case .bottom: CGPoint(x: wanted.minX, y: screen.free.maxY - came.height)
            default: frame(to, came.size, on: screen.free).origin
            }
            set(window, origin: origin)
            came = frame(of: window) ?? came
        }
        let isThere = abs(came.midX - wanted.midX) < 60 && abs(came.midY - wanted.midY) < 60
        return isThere || came != now ? .done(to: to, app: name) : .failed(app: name)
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
