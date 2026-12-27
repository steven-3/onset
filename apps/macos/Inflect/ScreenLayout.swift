import AppKit

struct ScreenLayout {
    let usable: CGRect
    let notch: CGRect?

    init(usable: CGRect, notch: CGRect?) {
        self.usable = usable
        self.notch = notch
    }

    #if BEHAVIOR || WALKTHROUGH
    /// Lets the checks see the bar around a notch on a Mac without one.
    static var pretendNotch: CGSize?
    #endif

    init(_ screen: NSScreen) {
        #if BEHAVIOR || WALKTHROUGH
        if let size = Self.pretendNotch {
            let bottom = screen.frame.maxY - size.height
            notch = CGRect(x: screen.frame.midX - size.width / 2, y: bottom, width: size.width, height: size.height)
            usable = CGRect(x: screen.frame.minX, y: screen.visibleFrame.minY, width: screen.frame.width,
                            height: min(screen.visibleFrame.maxY, bottom) - screen.visibleFrame.minY)
            return
        }
        #endif
        var area = screen.visibleFrame
        let top = screen.safeAreaInsets.top
        if top > 0, let left = screen.auxiliaryTopLeftArea, let right = screen.auxiliaryTopRightArea {
            let bottom = screen.frame.maxY - top
            // Widths only, so the result does not depend on which space AppKit reports the areas in.
            notch = CGRect(x: screen.frame.minX + left.width, y: bottom,
                           width: screen.frame.width - left.width - right.width, height: top)
            area.size.height = min(area.maxY, bottom) - area.minY
        } else {
            // An auto-hidden menu can return over a full-screen application.
            area.size.height = min(area.maxY, screen.frame.maxY - NSStatusBar.system.thickness) - area.minY
            notch = nil
        }
        usable = area
    }

    func anchor(for item: CGRect) -> CGRect {
        // Leave a row above the popup when even a compact bar won't fit beside it.
        let side = min(usable.width - LayoutSize.popover,
                       max(item.midX - usable.minX, usable.maxX - item.midX) - LayoutSize.popover / 2)
        let reserve = side < StripLayout.compact.width + 2 * Space.menu ? LayoutSize.strip.height + 2 * Space.small : 0
        return CGRect(x: item.minX, y: min(item.minY, usable.maxY - reserve), width: item.width, height: 1)
    }

    /// The notch the bar wraps around. None while an open popup needs the room below it.
    func hold(avoiding menu: CGRect?) -> CGSize? {
        guard let notch else { return nil }
        if let menu, menu.intersects(around(notch, width: LayoutSize.strip.width)) { return nil }
        return notch.size
    }

    /// Where the panel of the bar goes: around the notch, or below the menu bar.
    /// `height` is that of a bar that takes more than usual.
    func barFrame(avoiding menu: CGRect?, width: CGFloat = 0, height: CGFloat = 0) -> CGRect {
        guard let notch, let size = hold(avoiding: menu) else { return recordingFrame(avoiding: menu, height: height) }
        return around(notch, width: max(width, NotchLayout.width(size)), height: height)
    }

    private func around(_ notch: CGRect, width: CGFloat, height: CGFloat = 0) -> CGRect {
        let whole = width + 2 * NotchLayout.flare
        let height = max(height, notch.height + NotchLayout.drop(2))
        return CGRect(x: round(notch.midX - whole / 2), y: notch.maxY - height, width: whole, height: height)
    }

    func recordingFrame(avoiding menu: CGRect?, height: CGFloat = 0) -> CGRect {
        let size = CGSize(width: LayoutSize.strip.width, height: max(height, LayoutSize.strip.height))
        let center = notch?.midX ?? usable.midX
        let area = usable.insetBy(dx: Space.small, dy: 0)
        let width = min(size.width, area.width)
        var frame = CGRect(x: min(area.maxX - width, max(area.minX, round(center - width / 2))),
                           y: usable.maxY - size.height - Space.small,
                           width: width, height: size.height)
        if let menu, menu.insetBy(dx: -Space.unit, dy: 0).intersects(frame) {
            // A centered popup on a narrow display can leave less than a full
            // bar on either side. Constrain it there instead of moving it down.
            let left = menu.minX - usable.minX
            let right = usable.maxX - menu.maxX
            let side = max(left, right)
            let gap = side < width + 2 * Space.small ? Space.unit : Space.small
            guard side >= StripLayout.compact.width + 2 * gap else {
                let below = menu.minY - gap - size.height
                if below > usable.midY { frame.origin.y = below }
                return frame
            }
            frame.size.width = min(width, floor(side - 2 * gap))
            frame.origin.x = left >= right ? menu.minX - gap - frame.width : menu.maxX + gap
            frame.origin.y = usable.maxY - size.height - Space.small
        }
        return frame
    }
}
