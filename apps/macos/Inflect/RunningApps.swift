import AppKit
import InflectCore

/// The apps that run, the pages of System Settings and the display. Checks and the demo have made-up ones.
protocol RunningSource: AnyObject {
    /// Those with a place in the Dock, without Onset.
    func all() -> [FfiRunning]
    func handle(_ does: FfiAppDo, _ paths: [String]) async -> FfiAppWent
    func openPane(_ page: String) async -> Bool
    func sleepDisplay() async -> Bool
}

/// All of it is public API. To put a window into the Dock takes the permission for Accessibility that Onset has for pasting,
/// and the rest takes none.
final class RunningApps: RunningSource {
    private static var others: [NSRunningApplication] {
        NSWorkspace.shared.runningApplications.filter { $0.activationPolicy == .regular && $0.processIdentifier != getpid() }
    }

    static func path(_ app: NSRunningApplication) -> String? { app.bundleURL?.path }

    func all() -> [FfiRunning] {
        Self.others.compactMap { app in
            guard let file = app.bundleURL else { return nil }
            let own = file.deletingPathExtension().lastPathComponent
            return FfiRunning(name: app.localizedName ?? own, file: own, path: file.path, isInFront: app.isActive, isHidden: app.isHidden)
        }
    }

    func handle(_ does: FfiAppDo, _ paths: [String]) async -> FfiAppWent {
        if Trial.prints("\(does.rawValue)", paths.joined(separator: " ")) { return .done }
        let apps = Self.others.filter { Self.path($0).map(paths.contains) == true }
        guard !apps.isEmpty else { return .failed }
        switch does {
        case .hide: return apps.map { $0.hide() }.contains(true) ? .done : .failed
        case .minimize: return await FrontWindow.minimize(apps[0].processIdentifier) ? .done : .failed
        // As its menu does. It may ask about what is not saved, and then it stays open.
        case .quit:
            guard !apps.contains(where: { $0.bundleIdentifier == "com.apple.finder" }), apps.map({ $0.terminate() }).contains(true) else { return .failed }
            for _ in 0..<20 where !apps.allSatisfy(\.isTerminated) { try? await Task.sleep(for: .milliseconds(100)) }
            return apps.allSatisfy(\.isTerminated) ? .done : .waits
        }
    }

    /// The engine has a list of them. Nothing but a name of a page gets into the address.
    nonisolated static func pane(_ page: String) -> URL? {
        let isName = !page.isEmpty && page.unicodeScalars.allSatisfy { $0.isASCII && ($0.properties.isAlphabetic || "0123456789.-_?".unicodeScalars.contains($0)) }
        return isName ? URL(string: "x-apple.systempreferences:" + page) : nil
    }

    func openPane(_ page: String) async -> Bool {
        guard let page = Self.pane(page) else { return false }
        if Trial.prints("OPEN", page.absoluteString) { return true }
        return NSWorkspace.shared.open(page)
    }

    /// No API does it. This tool is a part of macOS, and needs no permission for it.
    @concurrent func sleepDisplay() async -> Bool {
        if await Trial.prints("SLEEP") { return true }
        let tool = Process()
        (tool.executableURL, tool.arguments) = (URL(filePath: "/usr/bin/pmset"), ["displaysleepnow"])
        guard (try? tool.run()) != nil else { return false }
        tool.waitUntilExit()
        return tool.terminationStatus == 0
    }
}
