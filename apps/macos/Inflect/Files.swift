import AppKit
import InflectCore

/// The files that "open my resume" can mean. Checks and the demo have made-up ones.
protocol FileSource: AnyObject {
    func find(_ search: FfiFileSearch) async -> [FfiFile]
    /// `shows`: in the Finder, and the file is not opened.
    func open(_ path: String, shows: Bool) async -> FfiFileWent
    func open(_ folder: FfiFolder) async -> FfiFileWent
}

/// Asks Spotlight, which knows the names, kinds and times of the files. Not one file is read, and none is looked for in
/// another way. Which of them fits, and which is only shown, is decided in blood/engine/helper/ask/files.blood.
final class SpotlightFiles: FileSource {
    private let home: URL
    /// The newest of them are taken, and more than these are not looked at.
    private static let most = 200, looked = 1_000
    /// In hundredths of a second.
    private static let patience = 200
    private final class Gathered { var isThere = false }

    init(home: URL = URL(filePath: NSHomeDirectory())) { self.home = home }

    func find(_ search: FfiFileSearch) async -> [FfiFile] {
        // "The last thing I downloaded" fits every file. The newest one is nearly always of the last weeks.
        if search.names.isEmpty, search.from == 0 {
            var recent = search
            recent.from = UInt64(max(0, Date.now.addingTimeInterval(-30 * 86_400).timeIntervalSince1970 * 1000))
            let some = await ask(recent)
            if !some.isEmpty { return some }
        }
        return await ask(search)
    }

    private func ask(_ search: FfiFileSearch) async -> [FfiFile] {
        let query = NSMetadataQuery()
        query.predicate = Self.predicate(search)
        query.searchScopes = scopes(search.place)
        query.sortDescriptors = Self.keys(search.by).map { NSSortDescriptor(key: $0, ascending: false) }
        let end = Gathered()
        let observer = NotificationCenter.default.addObserver(forName: .NSMetadataQueryDidFinishGathering, object: query, queue: .main) { _ in
            MainActor.assumeIsolated { end.isThere = true }
        }
        defer { NotificationCenter.default.removeObserver(observer) }
        guard query.start() else { return [] }
        defer { query.stop() }
        // What came until then is taken.
        for _ in 0..<Self.patience where !end.isThere { try? await Task.sleep(for: .milliseconds(10)) }
        query.disableUpdates()
        // One that was never opened has no time of its last use, so the order of the query alone would put it last.
        var worth: [(item: NSMetadataItem, path: String, time: UInt64)] = []
        for index in 0..<min(query.resultCount, Self.looked) {
            guard let item = query.result(at: index) as? NSMetadataItem, let path = item.value(forAttribute: NSMetadataItemPathKey) as? String,
                  Self.isWorth(path, below: home.path) else { continue }
            worth.append((item, path, Self.keys(search.by).compactMap { Self.time($0, of: item) }.max() ?? 0))
        }
        return worth.sorted { $0.time > $1.time }.prefix(Self.most).map { Self.file($0.path, $0.item) }
    }

    /// The library of the user and the folders of programs have thousands of names, and would push out what is meant.
    nonisolated static func isWorth(_ path: String, below home: String) -> Bool {
        guard !path.contains("/."), !path.contains("/node_modules/") else { return false }
        let library = home + "/Library/"
        return !path.hasPrefix(library) || ["Mobile Documents/", "CloudStorage/"].contains { path.hasPrefix(library + $0) }
    }

    private static func file(_ path: String, _ item: NSMetadataItem) -> FfiFile {
        FfiFile(path: path, types: item.value(forAttribute: NSMetadataItemContentTypeTreeKey) as? [String] ?? [],
                       added: time(added, of: item), changed: time(changed, of: item), used: time(used, of: item),
                       uses: (item.value(forAttribute: "kMDItemUseCount") as? NSNumber)?.uint64Value ?? 0,
                       isDownload: (item.value(forAttribute: NSMetadataItemWhereFromsKey) as? [Any])?.isEmpty == false)
    }

    private static func time(_ key: String, of item: NSMetadataItem) -> UInt64? {
        (item.value(forAttribute: key) as? Date).map { UInt64(max(0, $0.timeIntervalSince1970 * 1000)) }
    }

    private nonisolated static let added = NSMetadataItemDateAddedKey, changed = NSMetadataItemFSContentChangeDateKey, used = NSMetadataItemLastUsedDateKey

    /// Whoever changed a file has used it.
    nonisolated static func keys(_ by: FfiFileTime) -> [String] {
        switch by {
        case .added: [added]
        case .changed: [changed]
        case .used: [used, changed]
        }
    }

    /// What was said is only ever given to it, and never a part of how it is written.
    nonisolated static func predicate(_ search: FfiFileSearch) -> NSPredicate {
        let name = NSMetadataItemFSNameKey
        // `NSMetadataQuery` ends the app over an "and" or an "or" of a single part.
        func joined(_ all: [NSPredicate], _ how: NSCompoundPredicate.LogicalType) -> NSPredicate { all.count == 1 ? all[0] : NSCompoundPredicate(type: how, subpredicates: all) }
        func any(_ all: [NSPredicate]) -> NSPredicate { joined(all, .or) }
        var all = search.names.filter { !$0.isEmpty }.map { any($0.map { NSPredicate(format: "%K CONTAINS[cd] %@", name, $0) }) }
        if !search.endings.isEmpty { all.append(any(search.endings.map { NSPredicate(format: "%K ENDSWITH[c] %@", name, "." + $0) })) }
        if search.onlyFolders { all.append(NSPredicate(format: "%K == %@", NSMetadataItemContentTypeTreeKey, "public.folder")) }
        func date(_ ms: UInt64) -> NSDate { NSDate(timeIntervalSince1970: Double(ms) / 1000) }
        if search.from > 0 {
            all.append(any(keys(search.by).map { key in
                let from = NSPredicate(format: "%K >= %@", key, date(search.from))
                // Without an end it is later than a date of macOS can be.
                guard search.until < 32_503_680_000_000 else { return from }
                return joined([from, NSPredicate(format: "%K < %@", key, date(search.until))], .and)
            }))
        }
        return all.isEmpty ? NSPredicate(format: "%K LIKE %@", name, "*") : joined(all, .and)
    }

    private func scopes(_ place: FfiFolder) -> [Any] {
        switch place {
        case .anywhere, .home: [home, home.appending(path: "Library/Mobile Documents"), home.appending(path: "Library/CloudStorage")]
        default: [folder(place)]
        }
    }

    private func folder(_ place: FfiFolder) -> URL {
        func own(_ name: String) -> URL { home.appending(path: name, directoryHint: .isDirectory) }
        return switch place {
        case .anywhere, .home: home
        case .downloads: own("Downloads")
        case .documents: own("Documents")
        case .desktop: own("Desktop")
        case .pictures: own("Pictures")
        case .movies: own("Movies")
        case .music: own("Music")
        case .iCloud: own("Library/Mobile Documents/com~apple~CloudDocs")
        case .applications: URL(filePath: "/Applications", directoryHint: .isDirectory)
        }
    }

    func open(_ path: String, shows: Bool) async -> FfiFileWent {
        if Trial.prints(shows ? "SHOW" : "OPEN", path) { return shows ? .shown : .opened }
        let file = URL(filePath: path)
        if shows {
            NSWorkspace.shared.activateFileViewerSelecting([file])
            return .shown
        }
        return (try? await NSWorkspace.shared.open(file, configuration: .init())) != nil ? .opened : .failed
    }

    func open(_ place: FfiFolder) async -> FfiFileWent {
        let folder = folder(place)
        if Trial.prints("OPEN", folder.path) { return .opened }
        return (try? await NSWorkspace.shared.open(folder, configuration: .init())) != nil ? .opened : .failed
    }
}

/// `--print-pages`: a trial tells what it would open, and does not touch what whoever works on this Mac has open.
enum Trial {
    static func prints(_ words: String...) -> Bool {
        #if WALKTHROUGH
        if CommandLine.arguments.contains("--print-pages") {
            print(words.joined(separator: " "))
            return true
        }
        #endif
        return false
    }
}
