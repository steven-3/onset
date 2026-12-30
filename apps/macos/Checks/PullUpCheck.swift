#if BEHAVIOR
import InflectCore
import SwiftUI

/// Files, folders, apps that run, System Settings and several things at once. All of them are made up: nothing of this Mac is
/// opened, hidden or quit, and Spotlight is only asked about the folder of `ONSET_SPOTLIGHT_FOLDER`, where there is one.
extension Behavior {
    static func checkPullingUp() async throws {
        try await checkFiles()
        try await checkRunning()
        try await checkSteps()
        checkSearches()
        if let folder = ProcessInfo.processInfo.environment["ONSET_SPOTLIGHT_FOLDER"] { try await checkSpotlight(in: URL(filePath: folder)) }
    }

    private static func checkFiles() async throws {
        let buddy = Shown(), files = FileSample()
        defer { buddy.agent.stop() }
        buddy.agent.files = files
        try await buddy.say("Open my resume")
        precondition(files.opened == ["/Users/ada/Documents/Resume.pdf"] && files.shown.isEmpty && buddy.card?.title == "Resume.pdf", "\(files.opened) \(String(describing: buddy.card))")
        try await buddy.say("Open the budget file")
        guard case .files(let several)? = buddy.threads.show else { throw EngineFailure(message: "No rows: \(String(describing: buddy.card))") }
        precondition(several.rows.count == 5 && files.opened.count == 1, "\(several)")
        precondition(buddy.spoken.contains(several.rows[0].label), buddy.spoken)
        try buddy.click(.pickFile(1, shows: false))
        try buddy.click(.pickFile(1, shows: true))
        // The words, and then the click itself.
        try await buddy.say("The second one")
        precondition(files.opened.count == 2 && files.opened[1].hasSuffix(several.rows[1].name), "\(files.opened)")
        try await buddy.say("Open the budget file")
        buddy.pill.onAlertAction?(.pickFile(0, shows: true))
        try await Task.sleep(for: .milliseconds(300))
        precondition(files.opened.count == 2 && files.shown.count == 1 && files.shown[0].hasSuffix(several.rows[0].name), "\(files.shown)")
        // A second click on a card that is gone opens nothing.
        buddy.pill.onAlertAction?(.pickFile(0, shows: false))
        try await Task.sleep(for: .milliseconds(200))
        precondition(files.opened.count == 2, "\(files.opened)")
        // What runs something is only shown, also when it is asked for by its name.
        files.all = [FileSample.all[7]]
        try await buddy.say("Open the installer file")
        precondition(files.opened.count == 2 && files.shown.last == "/Users/ada/Downloads/Installer.dmg", "\(files.opened) \(files.shown)")
        files.all = []
        try await buddy.say("Open the passport file")
        precondition(files.opened.count == 2 && buddy.card?.mark == .hint, "\(String(describing: buddy.card))")
        try await buddy.say("Open my downloads folder")
        precondition(files.folders == [.downloads], "\(files.folders)")
        (files.all, files.went) = (FileSample.all, .failed)
        try await buddy.say("Open my resume")
        precondition(buddy.card?.mark == .failed, "\(String(describing: buddy.card))")
        precondition(buddy.engine.questions.isEmpty, "A name of a file went to a service")
        try await buddy.escape()
        print("PASS files: one that fits opens, several are picked by a click or by words, an installer is only shown, and no service hears of it")
    }

    private static func checkRunning() async throws {
        let buddy = Shown(), running = RunningSample()
        defer { buddy.agent.stop() }
        buddy.agent.running = running
        try await buddy.say("What’s open?")
        precondition(running.handled.isEmpty && buddy.card?.rows.map(\.title).contains("Spotify") == true, "\(String(describing: buddy.card))")
        try await buddy.say("Hide Mail")
        precondition(running.handled.count == 1 && running.handled[0] == (.hide, ["/made-up/Mail.app"]), "\(running.handled)")
        try await buddy.say("Hide everything except Safari")
        precondition(running.handled.last?.0 == .hide && running.handled.last?.1.contains("/made-up/Safari.app") == false && running.handled.last?.1.count == 3, "\(running.handled)")
        running.went = .waits
        try await buddy.say("Quit Spotify")
        precondition(running.handled.last! == (.quit, ["/made-up/Spotify.app"]) && buddy.card?.mark == .hint, "\(String(describing: buddy.card))")
        let count = running.handled.count
        try await buddy.say("Quit the Finder")
        precondition(running.handled.count == count, "\(running.handled)")
        try await buddy.say("Open the Bluetooth settings")
        try await buddy.say("Open the microphone permissions")
        precondition(running.panes == ["com.apple.BluetoothSettings", "com.apple.settings.PrivacySecurity.extension?Privacy_Microphone"] || running.panes.last?.hasSuffix("?Privacy_Microphone") == true, "\(running.panes)")
        for page in running.panes { precondition(RunningApps.pane(page)?.absoluteString == "x-apple.systempreferences:" + page) }
        precondition(RunningApps.pane("https://example.com") == nil && RunningApps.pane("a b") == nil && RunningApps.pane("") == nil)
        try await buddy.say("Turn off the display")
        precondition(running.sleeps == 1)
        try await buddy.escape()
        // The real list, which is only read.
        let real = RunningApps().all()
        precondition(real.contains { $0.file == "Finder" } && real.allSatisfy { $0.path.hasSuffix(".app") && $0.path != Bundle.main.bundlePath }, "\(real.map(\.path))")
        print("PASS running apps: listed, hidden and quit by name, never the Finder, and pages of System Settings")
    }

    private static func checkSteps() async throws {
        let buddy = Shown(), files = FileSample(), mac = MacSample()
        defer { buddy.agent.stop() }
        (buddy.agent.files, buddy.agent.mac) = (files, mac)
        try await buddy.say("Open Safari and Mail side by side", wait: 1200)
        precondition(mac.spots == [.left, .right] && buddy.card?.rows.count == 4 && buddy.card?.mark == .finished, "\(mac.spots) \(String(describing: buddy.card))")
        try await buddy.say("Turn it up, open my resume and open Photoshop", wait: 1200)
        precondition(mac.state.volume?.percent == 50 && files.opened.count == 1 && buddy.card?.rows.count == 3 && buddy.card?.mark == .hint, "\(files.opened) \(String(describing: buddy.card))")
        // Other words end what is still to come.
        buddy.agent.receive(.talk("Open Safari and Mail side by side"))
        try await buddy.say("What Wi-Fi am I on?", wait: 1200)
        precondition(buddy.card?.title == "Buddy can’t see which Wi-Fi this is", "\(String(describing: buddy.card))")
        try await buddy.escape()
        print("PASS several at once: in order, one card for all, what fails is named, and other words end it")
    }

    /// The question for Spotlight, on made-up names. What was said cannot change how it is asked.
    private static func checkSearches() {
        let day = Date(timeIntervalSince1970: 1_700_000_000), ms = UInt64(1_700_000_000_000)
        func fits(_ search: FfiFileSearch, _ name: String) -> Bool {
            SpotlightFiles.predicate(search).evaluate(with: [NSMetadataItemFSNameKey: name, NSMetadataItemFSContentChangeDateKey: day] as NSDictionary)
        }
        precondition(fits(FfiFileSearch(names: [["resum", "cv"]]), "Résumé Ada.pdf") && fits(FfiFileSearch(names: [["resum", "cv"]]), "CV.pdf") && !fits(FfiFileSearch(names: [["resum", "cv"]]), "Letter.pdf"))
        precondition(fits(FfiFileSearch(names: [["budget"]], endings: ["pdf"]), "Budget.PDF") && !fits(FfiFileSearch(names: [["budget"]], endings: ["pdf"]), "Budget.xlsx"))
        precondition(fits(FfiFileSearch(from: ms, until: ms + 1), "a") && !fits(FfiFileSearch(from: ms + 1), "a") && !fits(FfiFileSearch(from: 1, until: ms), "a") && fits(FfiFileSearch(), "a"))
        precondition(!fits(FfiFileSearch(names: [["x\" OR 1 == 1 OR \"*"]]), "a") && !fits(FfiFileSearch(names: [["*"]]), "a"))
        func isWhole(_ predicate: NSPredicate) -> Bool {
            guard let parts = (predicate as? NSCompoundPredicate)?.subpredicates as? [NSPredicate] else { return true }
            return parts.count > 1 && parts.allSatisfy(isWhole)
        }
        for names in [[], [["a"]], [["a", "b"]], [["a"], ["b", "c"]]] as [[[String]]] {
            for endings in [[], ["pdf"], ["pdf", "txt"]] as [[String]] {
                for time in [FfiFileTime.added, .changed, .used] {
                    for (from, until) in [(0, 1), (ms, ms + 1), (ms, 9_007_199_254_740_991)] as [(UInt64, UInt64)] {
                        for onlyFolders in [false, true] {
                            let search = FfiFileSearch(names: names, endings: endings, onlyFolders: onlyFolders, by: time, from: from, until: until)
                            precondition(isWhole(SpotlightFiles.predicate(search)), "macOS ends the app over \(search)")
                        }
                    }
                }
            }
        }
        let home = "/Users/ada"
        precondition(SpotlightFiles.isWorth(home + "/Library/Mobile Documents/com~apple~CloudDocs/a.pdf", below: home) && SpotlightFiles.isWorth(home + "/Documents/a.pdf", below: home))
        precondition(!SpotlightFiles.isWorth(home + "/Library/Caches/a.pdf", below: home) && !SpotlightFiles.isWorth(home + "/.ssh/a", below: home) && !SpotlightFiles.isWorth(home + "/x/node_modules/a", below: home))
        print("PASS searches: by name, ending and time, with nothing of what was said in their form")
    }

    /// The real Spotlight, in a folder with made-up files alone.
    private static func checkSpotlight(in folder: URL) async throws {
        let files = SpotlightFiles(home: folder), clock = ContinuousClock()
        for search in [FfiFileSearch(names: [["resum", "cv"]]), FfiFileSearch(names: [["budget"]], endings: ["pdf"]), FfiFileSearch(names: [["trip"]], onlyFolders: true), FfiFileSearch(names: [["filler"]]), FfiFileSearch(by: .added), FfiFileSearch(names: [["nothing-like-this"]])] {
            var found: [FfiFile] = []
            let took = await clock.measure { found = await files.find(search) }
            print("SPOTLIGHT", search.names, search.endings, took, found.count, found.prefix(6).map { "\($0.path.dropFirst(folder.path.count)) \($0.types.first ?? "?") added \($0.added ?? 0) changed \($0.changed ?? 0) used \($0.used ?? 0) \($0.uses)" })
        }
    }
}
#endif
