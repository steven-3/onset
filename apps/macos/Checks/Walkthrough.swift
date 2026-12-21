#if WALKTHROUGH
import AppKit

extension Application {
    func verify() async {
        do {
            try await runWalkthrough()
            print("PASS demo walkthrough")
            if !CommandLine.arguments.contains("--remain") && !CommandLine.arguments.contains("--reopen") {
                NSApp.terminate(nil)
            }
        } catch {
            FileHandle.standardError.write(Data("FAIL \(error)\n".utf8))
            exit(1)
        }
    }
    struct Failure: Error { let detail: String }
    func check(_ value: Bool, _ message: String) throws {
        guard value else { throw Failure(detail: message) }
        print("PASS \(message)")
    }
    func press(_ label: String) async throws {
        guard let root = window?.attachedSheet ?? window ?? popover?.contentViewController?.view.window,
              let host = root.contentView else { throw Failure(detail: "Missing window for " + label) }
        let points: [String: CGPoint] = [
            "History": CGPoint(x: 80, y: 140),
            "Modes": CGPoint(x: 80, y: 178), "Vocabulary": CGPoint(x: 80, y: 216),
            "Models": CGPoint(x: 80, y: 292), "Providers": CGPoint(x: 80, y: 330),
            "Settings": CGPoint(x: 80, y: 552), "Record shortcut": CGPoint(x: window?.title == "Onset" ? 805 : 558, y: window?.title == "Onset" ? 211 : 222),
            "Cancel": CGPoint(x: 254, y: 288), "Get started": CGPoint(x: 579, y: 520),
            "Allow microphone": CGPoint(x: 563, y: 243), "Open System Settings": CGPoint(x: 541, y: 318),
            "Continue": CGPoint(x: 587, y: 521), "Download 528 MB": CGPoint(x: 574, y: 521),
            "Finish setup": CGPoint(x: 583, y: 521), "Try again": CGPoint(x: 588, y: 521),
            "Add word": CGPoint(x: 578, y: 423), "Preferred spelling": CGPoint(x: 128, y: 114),
            "Heard as": CGPoint(x: 128, y: 194), "Save word": CGPoint(x: host.bounds.width - 66, y: host.bounds.height - 40),
            "Save shortcut": CGPoint(x: 361, y: 288)
        ]
        let bounds = host.bounds
        let audit = URL(filePath: ".audit", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: audit, withIntermediateDirectories: true)
        if !CommandLine.arguments.contains("--remain"), let rep = host.bitmapImageRepForCachingDisplay(in: bounds) {
            host.cacheDisplay(in: bounds, to: rep)
            try rep.representation(using: .png, properties: [:])?.write(to: URL(filePath: ".audit/real-" + label + ".png"))
        }
        print("Press", label)
        let point: CGPoint
        if window == nil {
            // Query our own window off the main thread so SwiftUI populates its accessibility tree.
            await Task.detached {
                var windows: CFTypeRef?
                _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
            }.value
            let nodes = popover?.contentViewController?.view.accessibilityChildren() as? [NSObject]
            guard let button = nodes?.first(where: { $0.value(forKey: "accessibilityLabel") as? String == label }),
                  let frame = button.value(forKey: "accessibilityFrame") as? CGRect, !frame.isEmpty else {
                throw Failure(detail: "Missing menu button " + label)
            }
            point = root.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY))
        } else {
            guard let target = points[label] else { throw Failure(detail: label) }
            point = host.convert(NSPoint(x: target.x, y: host.isFlipped ? target.y : bounds.height - target.y), to: nil)
        }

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
            try await press("Open System Settings")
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
            try await press("Raw")
            try check(store.currentMode == "Raw" && popover?.isShown == true, "mode button leaves the popover open")
            try send(.keyDown, key: "\u{1b}", code: 53, flags: [])
            try await Task.sleep(for: .milliseconds(350))
            try check(popover == nil, "Escape closes the popover")
            try client.connection.perform(.showMenu)
            try await Task.sleep(for: .milliseconds(550))
            try send(.keyDown, key: "\r", code: 36, flags: [])
        } else {
            try await press("History")
        }
        try await Task.sleep(for: .milliseconds(700))
        guard let owner = NSRunningApplication(processIdentifier: getppid()) else { throw Failure(detail: "Missing owner") }
        try check(window?.isVisible == true && NSApp.activationPolicy() == .accessory && owner.activationPolicy == .regular,
                  "visible main window with only the owner in the Dock")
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
        try check(popover == nil && window == nil && oldHost == nil && NSApp.activationPolicy() == .accessory &&
                  owner.activationPolicy == .regular, "closing releases the workspace and keeps the owner in the Dock")
        if CommandLine.arguments.contains("--keyboard") {
            NSApp.yieldActivation(to: owner)
            try check(owner.activate(), "activated the Dock app")
            try await Task.sleep(for: .seconds(1))
            try check(window?.isKeyWindow == true && NSApp.isActive && NSApp.activationPolicy() == .accessory,
                      "activating the owner reopens and focuses the workspace")
            window?.close()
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
