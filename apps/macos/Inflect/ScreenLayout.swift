import AppKit

struct ScreenLayout {
    let usable: CGRect
    let notch: CGRect?

    init(usable: CGRect, notch: CGRect?) {
        self.usable = usable
        self.notch = notch
    }

    init(_ screen: NSScreen) {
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

    func recordingFrame(avoiding menu: CGRect?) -> CGRect {
        let size = LayoutSize.strip
        let center = notch?.midX ?? usable.midX
        let area = usable.insetBy(dx: Space.small, dy: 0)
        let width = min(size.width, area.width)
        var frame = CGRect(x: min(area.maxX - width, max(area.minX, round(center - width / 2))),
                           y: usable.maxY - size.height - (notch == nil ? Space.small : 0),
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
