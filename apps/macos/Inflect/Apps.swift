import AppKit
import InflectCore

/// The apps that "open Spotify" can mean. Checks and the demo have made-up ones.
protocol AppSource: AnyObject {
    func installed() async -> [FfiApp]
    /// Brings it to the front, and starts it where it does not run yet.
    func open(_ path: String) async -> Bool
}

/// Those in the folders where macOS and people keep them. Nothing else on the disk is looked at.
final class InstalledApps: AppSource {
    private nonisolated static let folders = ["/Applications", NSHomeDirectory() + "/Applications", "/System/Applications", "/System/Applications/Utilities",
                                              "/System/Cryptexes/App/System/Applications"]

    @concurrent func installed() async -> [FfiApp] { Self.apps(in: Self.folders) + [Self.app(URL(filePath: "/System/Library/CoreServices/Finder.app"))] }

    /// Also those in a folder of their own, such as the ones of Adobe.
    nonisolated static func apps(in folders: [String]) -> [FfiApp] {
        func list(_ folder: URL) -> [URL] {
            (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.isDirectoryKey], options: .skipsHiddenFiles)) ?? []
        }
        return folders.flatMap { folder in
            let all = list(URL(filePath: folder)).sorted { $0.path < $1.path }
            let deeper = all.filter { $0.pathExtension.isEmpty && (try? $0.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory == true }
            return (all + deeper.flatMap(list)).filter { $0.pathExtension == "app" }.map(app)
        }
    }

    private nonisolated static func app(_ file: URL) -> FfiApp {
        let shown = FileManager.default.displayName(atPath: file.path)
        return FfiApp(name: shown.hasSuffix(".app") ? String(shown.dropLast(4)) : shown, file: file.deletingPathExtension().lastPathComponent, path: file.path)
    }

    func open(_ path: String) async -> Bool {
        #if WALKTHROUGH
        if CommandLine.arguments.contains("--print-pages") {
            print("OPEN", path)
            return true
        }
        #endif
        return (try? await NSWorkspace.shared.openApplication(at: URL(filePath: path), configuration: .init())) != nil
    }
}
