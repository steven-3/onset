import SwiftUI

private final class PictureWindow: NSWindow {
    override func constrainFrameRect(_ frame: NSRect, to screen: NSScreen?) -> NSRect { frame }
}

enum SnapshotRenderer {
    static var wallpaper: NSImage?
    static var pages = Set<String>()

    static func wants(_ folder: String, _ name: String) -> Bool {
        pages.isEmpty || pages.contains(folder + "/" + name)
    }

    static func writePair(to directory: URL, name: String, size: CGSize = CGSize(width: 1040, height: 760),
                          @ViewBuilder content: () -> some View) throws {
        guard wants(directory.lastPathComponent, name) else { return }
        for scheme in [ColorScheme.light, .dark] {
            let suffix = scheme == .dark ? "dark" : "light"
            try write(to: directory, name: "\(name)-\(suffix)", size: size, scheme: scheme, content: content)
        }
    }

    static func write(to directory: URL, name: String, size: CGSize, scheme: ColorScheme,
                      @ViewBuilder content: () -> some View) throws {
        try autoreleasepool {
            let board = content().frame(width: size.width, height: size.height).environment(\.colorScheme, scheme)
            let file = directory.appending(path: name + ".png")
            let view = board.transaction { $0.disablesAnimations = true }
            if let wallpaper {
                try photograph(view, desktop: wallpaper, size: size, scheme: scheme, file: file)
            } else {
                try capture(view, size: size, scheme: scheme).write(to: file, options: .atomic)
            }
        }
    }

    /// One for all pictures. AppKit keeps a closed window until the app handles events, which a run never
    /// does, so a window for each picture left almost 200 of them with WindowServer.
    private static let window = PictureWindow(contentRect: .zero, styleMask: [.borderless], backing: .buffered, defer: false)

    /// AppKit's bitmap cache omits the glass. Capture only this window, with a supplied desktop
    /// inside it, so no other app or part of the user's screen enters the picture.
    private static func photograph(_ board: some View, desktop: NSImage, size: CGSize,
                                   scheme: ColorScheme, file: URL) throws {
        let canvas = CGSize(width: size.width + 2 * GlassToken.proofMargin, height: size.height + 2 * GlassToken.proofMargin)
        let scene = board.environment(\.desktopInWindow, true)
            .shadow(color: Color(nsColor: Ink.barShadow).opacity(DesignTokens.Bar.shadowAlpha),
                    radius: DesignTokens.Bar.shadowBlur, y: DesignTokens.Bar.shadowDrop)
            .frame(width: canvas.width, height: canvas.height)
            .background { Image(nsImage: desktop).resizable().scaledToFill() }
            .clipped()
        let host = NSHostingView(rootView: scene)
        host.sizingOptions = []
        window.appearance = NSAppearance(named: scheme == .dark ? .darkAqua : .aqua)
        window.setFrame(NSRect(origin: .zero, size: canvas), display: false)
        window.contentView = host
        window.ignoresMouseEvents = true
        window.orderBack(nil)
        defer { window.contentView = nil }
        host.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        RunLoop.current.run(until: Date(timeIntervalSinceNow: DesignTokens.DurationSeconds.change))
        let tool = Process()
        tool.executableURL = URL(filePath: "/usr/sbin/screencapture")
        tool.arguments = ["-x", "-o", "-l\(window.windowNumber)", file.path]
        try tool.run()
        tool.waitUntilExit()
        guard tool.terminationStatus == 0 else { throw CocoaError(.fileWriteUnknown) }
    }

    static func endPictures() {
        window.orderOut(nil)
        wallpaper = nil
        pages = []
    }

    private static func capture(_ board: some View, size: CGSize, scheme: ColorScheme) throws -> Data {
        NSAnimationContext.beginGrouping()
        NSAnimationContext.current.duration = 0
        NSAnimationContext.current.allowsImplicitAnimation = false
        defer { NSAnimationContext.endGrouping() }
        let bounds = NSRect(origin: .zero, size: size)
        window.setContentSize(size)
        window.appearance = NSAppearance(named: scheme == .dark ? .darkAqua : .aqua)
        let host = NSHostingView(rootView: board)
        host.sizingOptions = []
        host.frame = bounds
        window.contentView = host
        defer { window.contentView = nil }
        host.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        // AppKit text fields can invalidate their intrinsic size on first display.
        host.layoutSubtreeIfNeeded()
        guard let rep = host.bitmapImageRepForCachingDisplay(in: bounds) else {
            throw CocoaError(.fileWriteUnknown)
        }
        host.cacheDisplay(in: bounds, to: rep)
        guard let image = rep.cgImage,
              let context = CGContext(data: nil, width: Int(size.width), height: Int(size.height), bitsPerComponent: 8,
                                     bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                     bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { throw CocoaError(.fileWriteUnknown) }
        context.interpolationQuality = .high
        context.draw(image, in: bounds)
        guard let output = context.makeImage(),
              let data = NSBitmapImageRep(cgImage: output).representation(using: .png, properties: [:])
        else { throw CocoaError(.fileWriteUnknown) }
        return data
    }
}
