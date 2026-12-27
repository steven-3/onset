import AppKit
import InflectCore

/// Takes a picture of the screen. Checks and the demo have a made-up one, and never look at the screen
/// of this Mac.
protocol ScreenshotTaker: AnyObject {
    func take(_ of: FfiShotOf, copies: Bool) async -> FfiTalkDone
}

/// The system's own screenshots: the same sound, the same folder and the same name.
final class SystemScreenshots: ScreenshotTaker {
    func take(_ of: FfiShotOf, copies: Bool) async -> FfiTalkDone {
        guard CGPreflightScreenCaptureAccess() else {
            // macOS asks once, and here only. After that only System Settings can allow it.
            CGRequestScreenCaptureAccess()
            return .shotRefused
        }
        let file = copies ? nil : Self.file(settings: UserDefaults(suiteName: "com.apple.screencapture"), at: .now)
        let before = NSPasteboard.general.changeCount
        let tool = Process()
        tool.executableURL = URL(filePath: "/usr/sbin/screencapture")
        tool.arguments = Self.target(of) + (file.map { ["-t", $0.pathExtension, $0.path] } ?? ["-c"])
        let status = await withCheckedContinuation { (done: CheckedContinuation<Int32?, Never>) in
            tool.terminationHandler = { done.resume(returning: $0.terminationStatus) }
            do { try tool.run() } catch {
                tool.terminationHandler = nil
                done.resume(returning: nil)
            }
        }
        if let file, FileManager.default.fileExists(atPath: file.path) { return .shotSaved(path: file.path) }
        if copies, NSPasteboard.general.changeCount != before { return .shotCopied }
        // Without a picture, somebody who had to pick a part pressed Escape.
        return of == .part && status != nil ? .shotCancelled : .shotFailed
    }

    private static func target(_ of: FfiShotOf) -> [String] {
        switch of {
        case .part: return ["-i"]
        case .window:
            // Without one in front the user points at it.
            guard let front = NSWorkspace.shared.frontmostApplication,
                  let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[CFString: Any]],
                  let window = window(of: front.processIdentifier, in: windows) else { return ["-i", "-W"] }
            return ["-l\(window)"]
        case .screen:
            let number = FloatingPanel.focusedScreen()?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID
            let place = CGDisplayBounds(number ?? CGMainDisplayID())
            return ["-R", [place.minX, place.minY, place.width, place.height].map { "\(Int($0))" }.joined(separator: ",")]
        }
    }

    /// The window in front of an app, from a list that goes from front to back. Panels and menus are on
    /// other layers, and some apps keep tiny windows that nobody sees.
    static func window(of app: pid_t, in windows: [[CFString: Any]]) -> Int? {
        windows.first { window in
            let bounds = (window[kCGWindowBounds] as? NSDictionary).flatMap { CGRect(dictionaryRepresentation: $0) } ?? .zero
            return window[kCGWindowOwnerPID] as? pid_t == app && window[kCGWindowLayer] as? Int == 0
                && window[kCGWindowAlpha] as? Double != 0 && min(bounds.width, bounds.height) > 40
        }?[kCGWindowNumber] as? Int
    }

    /// Where the user has their screenshots go, named as macOS names them.
    static func file(settings: UserDefaults?, at time: Date) -> URL {
        let files = FileManager.default
        let desktop = files.urls(for: .desktopDirectory, in: .userDomainMask).first ?? files.homeDirectoryForCurrentUser
        let chosen = settings?.string(forKey: "location").map { URL(filePath: ($0 as NSString).expandingTildeInPath, directoryHint: .isDirectory) }
        var isFolder: ObjCBool = false
        let folder = chosen.flatMap { files.fileExists(atPath: $0.path, isDirectory: &isFolder) && isFolder.boolValue ? $0 : nil } ?? desktop
        let kind = settings?.string(forKey: "type").flatMap { ["png", "jpg", "heic", "tiff", "gif", "bmp", "pdf"].contains($0) ? $0 : nil } ?? "png"
        // The times of day have a colon, which no file name may have.
        let clock = time.formatted(date: .omitted, time: .standard).replacingOccurrences(of: ":", with: ".")
        let day = time.formatted(Date.ISO8601FormatStyle(timeZone: .current).year().month().day())
        let name = "\(settings?.string(forKey: "name") ?? "Screenshot") \(day) at \(clock)".replacingOccurrences(of: "/", with: "-")
        var file = folder.appending(path: "\(name).\(kind)"), count = 2
        while files.fileExists(atPath: file.path) {
            file = folder.appending(path: "\(name) (\(count)).\(kind)")
            count += 1
        }
        return file
    }
}
