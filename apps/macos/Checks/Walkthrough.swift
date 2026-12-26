#if WALKTHROUGH
import AppKit

extension Application {
    func verify() async {
        do {
            if CommandLine.arguments.contains("--update") { try await runUpdate() }
            else { try await runWalkthrough() }
            say("PASS demo walkthrough")
            if !CommandLine.arguments.contains("--remain") && !CommandLine.arguments.contains("--reopen") {
                NSApp.terminate(nil)
            }
        } catch {
            FileHandle.standardError.write(Data("FAIL \(error)\n".utf8))
            exit(1)
        }
    }
    struct Failure: Error { let detail: String }
    /// Not `print`: a fresh start in place drops what is still in its buffer.
    func say(_ line: String) { FileHandle.standardOutput.write(Data((line + "\n").utf8)) }
    func check(_ value: Bool, _ message: String) throws {
        guard value else { throw Failure(detail: message) }
        say("PASS \(message)")
    }
    private static func elements(_ view: NSObject) -> [NSObject] {
        guard view.responds(to: NSSelectorFromString("accessibilityChildren")),
              let children = view.value(forKey: "accessibilityChildren") as? [NSObject] else { return [] }
        return children + children.flatMap { elements($0) }
    }
    func press(_ label: String) async throws {
        guard let root = window?.attachedSheet ?? window ?? popover?.contentViewController?.view.window,
              let host = root.contentView else { throw Failure(detail: "Missing window for " + label) }
        let bounds = host.bounds
        let audit = URL(filePath: ".audit", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: audit, withIntermediateDirectories: true)
        if !CommandLine.arguments.contains("--remain"), let rep = host.bitmapImageRepForCachingDisplay(in: bounds) {
            host.cacheDisplay(in: bounds, to: rep)
            try rep.representation(using: .png, properties: [:])?.write(to: URL(filePath: ".audit/real-" + label + ".png"))
        }
        print("Press", label)
        // Query our own window off the main thread so SwiftUI populates its accessibility tree.
        await Task.detached {
            var windows: CFTypeRef?
            _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
        }.value
        let controls: Set<String> = ["AXButton", "AXTextField", "AXCheckBox", "AXMenuButton", "AXRadioButton"]
        guard let control = Self.elements(host).first(where: {
            $0.value(forKey: "accessibilityLabel") as? String == label && controls.contains($0.value(forKey: "accessibilityRole") as? String ?? "")
        }), let frame = control.value(forKey: "accessibilityFrame") as? CGRect, !frame.isEmpty else {
            throw Failure(detail: "Missing control " + label)
        }
        let point = root.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY))

        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            guard let event = NSEvent.mouseEvent(with: type, location: point, modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: root.windowNumber,
                context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else { throw Failure(detail: label) }
            NSApp.postEvent(event, atStart: false)
        }
        try await Task.sleep(for: .milliseconds(450))
    }
    private func runWalkthrough() async throws {
        try await Task.sleep(for: .milliseconds(550))
        if window != nil {
            try await press("Get started")
            try await press("Allow microphone")
            try await press("Open Accessibility in System Settings")
            try await press("Continue")
            try await press("Download 528 MB")
            try await Task.sleep(for: .seconds(5))
            if store.installed.isEmpty {
                try await press("Try again")
                try await Task.sleep(for: .seconds(5))
            }
            try await press("Continue")
            try await press("Record shortcut")
            try send(.keyDown, key: "r", code: 15, flags: [.control, .shift])
            try await Task.sleep(for: .milliseconds(200))
            try await press("Save shortcut")
            try check(store.settings.hotkey.key == "R", "shortcut saved")
            try send(.keyDown, key: "r", code: 15, flags: [.control, .shift])
            try await Task.sleep(for: .milliseconds(500))
            try check(store.status == .recording(.hold), "setup shortcut began recording")
            try send(.keyUp, key: "r", code: 15, flags: [])
            try await Task.sleep(for: .milliseconds(950))
            try check(store.lastEntry?.finalText == "See you this afternoon.", "setup trial finished")
            try await press("Finish setup")
        }
        if CommandLine.arguments.contains("--cold-menu") {
            try check(popover?.isShown == true, "reopened from the status item after retiring panels")
        } else {
            try client.connection.perform(.showMenu)
            print("PASS status item visible with template image")
            try await Task.sleep(for: .milliseconds(550))
        }
        try check(popover?.isShown == true, "popover open")
        if CommandLine.arguments.contains("--keyboard") {
            try await press("Casual")
            try check(store.pickedName == "Casual" && popover?.isShown == true, "mode button leaves the popover open")
            store.error = "The disk is full."
            try send(.keyDown, key: "\u{1b}", code: 53, flags: [])
            try await Task.sleep(for: .milliseconds(350))
            try check(popover == nil && window == nil, "Escape closes the popover")
            try check(store.error == nil, "an error shown in the popover ends with it")
            try client.connection.perform(.showMenu)
            try await Task.sleep(for: .milliseconds(550))
            try send(.keyDown, key: "\r", code: 36, flags: [])
        } else {
            try await press("Open Onset")
        }
        try await Task.sleep(for: .milliseconds(700))
        guard let owner = NSRunningApplication(processIdentifier: getppid()) else { throw Failure(detail: "Missing owner") }
        func inDock() -> Bool { NSApp.activationPolicy() == .regular && owner.activationPolicy == .accessory }
        try check(window?.isVisible == true && inDock(), "visible main window in the one process with a Dock icon")
        try check(NSApp.isActive && NSWorkspace.shared.menuBarOwningApplication == .current, "the menu bar is this window's")
        try await checkMenus()
        for section in SectionName.allCases {
            try await press(section.rawValue)
            try check(store.section == section, "selected \(section.rawValue)")
        }
        if CommandLine.arguments.contains("--keyboard") {
            try send(.keyDown, key: "1", code: 18, flags: .command)
            try await Task.sleep(for: .milliseconds(200))
            try check(store.section == .history, "Command-1 navigation")
            try send(.keyDown, key: ",", code: 43, flags: .command)
            try await Task.sleep(for: .milliseconds(200))
            try check(store.section == .settings, "Command-comma navigation")
        }
        try await press("Record shortcut")
        try check(window?.attachedSheet != nil, "recorder presented")
        try await press("Cancel")
        try check(window?.attachedSheet == nil, "recorder dismissed")
        weak let oldHost = window?.contentView
        window?.close()
        try await Task.sleep(for: .seconds(1))
        try check(popover == nil && window == nil && oldHost == nil && inDock(),
                  "closing releases the workspace and keeps the Dock icon")
        if CommandLine.arguments.contains("--keyboard") {
            // macOS sends a second launch from Finder or Spotlight to either process.
            let options = NSWorkspace.OpenConfiguration()
            options.activates = true
            _ = try await NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: options)
            try await Task.sleep(for: .seconds(1))
            try check(window?.isKeyWindow == true && NSApp.isActive && inDock(),
                      "opening the app again reopens and focuses the workspace")
            window?.miniaturize(nil)
            try await Task.sleep(for: .seconds(1))
            try check(window?.isMiniaturized == true && inDock(), "minimized with the Dock icon in place")
            _ = applicationShouldHandleReopen(NSApp, hasVisibleWindows: false)
            try await Task.sleep(for: .seconds(1))
            try check(window?.isMiniaturized == false && window?.isKeyWindow == true, "the Dock icon restores a minimized window")
            window?.close()
        }
    }
    private func pressUpdate(_ title: String) throws {
        guard let button = updateAlert?.buttons.first(where: { $0.title == title }) else {
            throw Failure(detail: "The update pop-up has no \(title)")
        }
        button.performClick(nil)
    }

    /// An update that this copy must refuse, asked for with no window open and installed in the middle
    /// of a dictation. Needs `--show --update refused`. With `--update current` there is none.
    private func runUpdate() async throws {
        func reach(_ message: String, _ done: (UpdateState) -> Bool) async throws {
            for _ in 0..<600 where !done(store.updateState) { try await Task.sleep(for: .milliseconds(50)) }
            try check(done(store.updateState), message + ": " + store.updateState.line)
            // Long enough to read, and to take a picture of.
            try await Task.sleep(for: .milliseconds(600))
        }
        func shown() -> Bool { updateAlert?.window.isVisible == true && window == nil }
        try await Task.sleep(for: .milliseconds(800))
        window?.close()
        try await choose("Onset", "Check for Updates…")
        try await reach("checking") { $0 == .checking }
        try check(shown(), "the pop-up shows without a window")
        if CommandLine.arguments.contains("current") {
            try await reach("up to date") { $0 == .upToDate }
            try check(shown() && updateAlert?.title == CoreCopy.updateCurrent, "the pop-up has the answer")
            // For a picture.
            try await Task.sleep(for: .seconds(2))
            try pressUpdate(CoreCopy.updateClose)
            return try check(updateAlert == nil && window == nil, "closing the pop-up opens nothing")
        }
        try pressUpdate(CoreCopy.updateClose)
        try await reach("downloading goes on after the pop-up closed") { if case .downloading = $0 { true } else { false } }
        try check(updateAlert == nil, "a step of the update does not bring the pop-up back")
        try await choose("Onset", "Check for Updates…")
        try await reach("ready") { if case .ready = $0 { true } else { false } }
        try check(shown(), "the pop-up offers the update")
        try pressUpdate(CoreCopy.updateLater)
        try check(updateAlert == nil, "Later closes the pop-up")
        if case .ready = store.updateState {} else { throw Failure(detail: "Later dropped the update") }
        try await choose("Onset", "Check for Updates…")
        try store.engine.beginDictation(.handsFree)
        try pressUpdate(CoreCopy.updateRestart)
        try await reach("a click during a dictation waits") { if case .waitingToInstall = $0 { true } else { false } }
        try check(store.status == .recording(.handsFree), "the dictation goes on beside the pop-up")
        try store.engine.endDictation()
        try await reach("installing after the dictation") { if case .applying = $0 { true } else { false } }
        try await reach("refused") { if case .failed(.replaceByHand, _) = $0 { true } else { false } }
        try check(shown() && updateAlert?.buttons.contains { $0.title == CoreCopy.updateOpenReleases } == true,
                  "the pop-up says why and offers Releases")
        try pressUpdate(CoreCopy.updateClose)
        try client.connection.perform(.showMenu)
        try await Task.sleep(for: .seconds(1))
        try check(popover?.isShown == true, "the popover shows the update")
        popover?.performClose(nil)
    }

    private func item(_ menu: String, _ title: String) throws -> (NSMenu, Int) {
        guard let menu = NSApp.mainMenu?.item(withTitle: menu)?.submenu else { throw Failure(detail: "Missing menu " + menu) }
        menu.update()
        let index = menu.indexOfItem(withTitle: title)
        guard index >= 0 else { throw Failure(detail: "Missing \(title) in \(menu.title)") }
        return (menu, index)
    }
    private func choose(_ menu: String, _ title: String) async throws {
        let (menu, index) = try item(menu, title)
        guard menu.item(at: index)?.isEnabled == true else { throw Failure(detail: title + " is disabled") }
        menu.performActionForItem(at: index)
        try await Task.sleep(for: .milliseconds(450))
    }

    private func checkMenus() async throws {
        let expected: [(String, [String])] = [
            ("Onset", ["About Onset", "Check for Updates…", "Settings…", "Services", "Hide Onset", "Hide Others", "Show All", "Quit Onset"]),
            ("File", ["Close"]),
            ("Edit", ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All", "Find in History"]),
            ("View", SectionName.allCases.map(\.rawValue) + ["Hide Sidebar"]),
            ("Window", ["Minimize", "Zoom", "Bring All to Front"]),
            ("Help", ["Onset Help", "Onset Releases", "Run Setup…"])
        ]
        try check(NSApp.mainMenu?.items.map(\.title) == expected.map(\.0), "menus in the standard order")
        // AppKit adds items of its own to Edit, View and Window.
        let own = expected.allSatisfy { menu, titles in
            NSApp.mainMenu?.item(withTitle: menu)?.submenu?.items.map(\.title).filter(titles.contains) == titles
        }
        try check(own, "every menu has its items")
        try check(NSApp.windowsMenu?.title == "Window" && NSApp.helpMenu?.title == "Help" && NSApp.servicesMenu?.title == "Services"
                  && NSApp.windowsMenu?.items.contains { $0.title == "Onset" } == true, "system menus with the open window listed")
        store.section = .models
        try await Task.sleep(for: .milliseconds(300))
        for (menu, title, works) in [
            ("File", "Close", true), ("Window", "Minimize", true), ("Window", "Zoom", true), ("Onset", "Settings…", true),
            ("Onset", "Hide Onset", true), ("Edit", "Paste", false), ("Edit", "Undo", false), ("Edit", "Find in History", true)
        ] {
            let (submenu, index) = try item(menu, title)
            try check(submenu.item(at: index)?.isEnabled == works, "\(title) is \(works ? "enabled" : "disabled") without a text field")
        }
        try await choose("Edit", "Find in History")
        try check(store.section == .history && window?.firstResponder is NSTextView, "Find in History puts the caret in the search field")
        window?.makeFirstResponder(nil)
        for section in SectionName.allCases {
            try await choose("View", section.rawValue)
            let (menu, index) = try item("View", section.rawValue)
            try check(store.section == section && menu.item(at: index)?.state == .on, "View opens \(section.rawValue)")
        }
        try await choose("View", "Hide Sidebar")
        try check(!store.sidebar, "View hides the sidebar")
        try await choose("View", "Show Sidebar")
        try check(store.sidebar, "View shows the sidebar")
        store.section = .history
        try await choose("Onset", "Check for Updates…")
        let first = updateAlert?.window
        try check(first?.isVisible == true && store.updateState == .checking && store.section == .history,
                  "Check for Updates… starts the check in a pop-up and leaves the page alone")
        try await choose("Onset", "Check for Updates…")
        try check(updateAlert?.window === first && first?.isKeyWindow == true, "a second click brings the pop-up forward")
        try await Task.sleep(for: .seconds(2))
        try check(store.updateState == .upToDate && updateAlert?.title == CoreCopy.updateCurrent, "the pop-up has the answer")
        try pressUpdate(CoreCopy.updateClose)
        try check(updateAlert == nil && window?.isVisible == true, "closing the pop-up leaves the window")
        try await checkMenuStaysOpen()
    }

    private final class Track { var opened: ContinuousClock.Instant?; var closed: ContinuousClock.Instant? }

    /// The Onset menu used to close by itself when focus went from one process to the other.
    private func checkMenuStaysOpen() async throws {
        for item in NSApp.mainMenu?.items ?? [] {
            let track = Track()
            let watches = [(NSMenu.didBeginTrackingNotification, true), (NSMenu.didEndTrackingNotification, false)].map { name, begins in
                NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) { _ in
                    MainActor.assumeIsolated {
                        guard begins else { track.closed = .now; return }
                        track.opened = .now
                        RunLoop.main.add(Timer(timeInterval: 1, repeats: false) { _ in
                            MainActor.assumeIsolated { NSApp.mainMenu?.items.forEach { $0.submenu?.cancelTracking() } }
                        }, forMode: .common)
                    }
                }
            }
            defer { watches.forEach(NotificationCenter.default.removeObserver) }
            // As a click on the menu title.
            _ = item.accessibilityPerformPress()
            try await Task.sleep(for: .milliseconds(1700))
            guard let opened = track.opened, let closed = track.closed else { throw Failure(detail: "\(item.title) did not open") }
            try check(opened.duration(to: closed) > .milliseconds(900) && NSApp.isActive, "the open \(item.title) menu stays open")
        }
    }
    func send(_ type: NSEvent.EventType, key: String, code: UInt16, flags: NSEvent.ModifierFlags) throws {
        guard let window = self.window?.attachedSheet ?? self.window ?? popover?.contentViewController?.view.window,
              let event = NSEvent.keyEvent(with: type, location: .zero, modifierFlags: flags,
                                           timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                                           context: nil, characters: key, charactersIgnoringModifiers: key,
                                           isARepeat: false, keyCode: code) else { throw Failure(detail: "Missing key window") }
        NSApp.postEvent(event, atStart: true)
    }
}
#endif
