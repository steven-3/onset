import SwiftUI

enum SnapshotRenderer {
    static func writePair(to directory: URL, name: String, size: CGSize = CGSize(width: 1040, height: 760),
                          @ViewBuilder content: () -> some View) throws {
        for scheme in [ColorScheme.light, .dark] {
            let suffix = scheme == .dark ? "dark" : "light"
            try write(to: directory, name: "\(name)-\(suffix)", size: size, scheme: scheme, content: content)
        }
    }

    static func write(to directory: URL, name: String, size: CGSize, scheme: ColorScheme,
                      @ViewBuilder content: () -> some View) throws {
        try autoreleasepool {
            let board = content().frame(width: size.width, height: size.height).environment(\.colorScheme, scheme)
            let data = try capture(board.transaction { $0.disablesAnimations = true }, size: size, scheme: scheme)
            try data.write(to: directory.appending(path: name + ".png"), options: .atomic)
        }
    }

    /// One for all pictures. AppKit keeps a closed window until the app handles events, which a run never
    /// does, so a window for each picture left almost 200 of them with WindowServer.
    private static let window = NSWindow(contentRect: .zero, styleMask: [.borderless], backing: .buffered, defer: false)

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
