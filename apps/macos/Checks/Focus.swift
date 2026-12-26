import AppKit

@main
final class FocusProbe: NSObject, NSApplicationDelegate {
    let panel = NSPopover()
    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    let field = NSTextField(string: "Test insertion point")
    var monitoring = false
    var lostFocus = false

    static func main() {
        let app = NSApplication.shared
        let delegate = FocusProbe()
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }
    }

    func applicationDidResignActive(_ notification: Notification) { if monitoring { lostFocus = true } }

    func applicationDidFinishLaunching(_ notification: Notification) {
        Task {
            do {
                if CommandLine.arguments.contains("--yield-on-exit") {
                    guard let pid = Int32(CommandLine.arguments.last!),
                          let owner = NSRunningApplication(processIdentifier: pid), owner.bundleIdentifier == "app.onset.mac" else {
                        throw Failure(detail: "Missing Onset window process")
                    }
                    try await Task.sleep(for: .milliseconds(500))
                    NSApp.yieldActivation(to: owner)
                    owner.activate()
                    NSApp.terminate(nil)
                    return
                }
                if CommandLine.arguments.contains("--while-starting") {
                    try await checkEarlyActivation()
                    NSApp.terminate(nil)
                    return
                }
                try await checkFocus()
                print("PASS another app kept its key window, first responder and caret")
                monitoring = false
                panel.close()
                try await checkReturn()
                try await checkCrashAndQuit()
                try await checkLogin()
                try await checkQuietRestart()
                // It leaves the focus with whatever comes after Onset, so nothing follows it.
                try await checkRepeatedCrash()
                NSApp.terminate(nil)
            } catch {
                print("FAIL", error)
                exit(1)
            }
        }
    }
    struct Failure: Error { let detail: String }

    /// Someone can switch to Onset before it has finished starting.
    private func checkEarlyActivation() async throws {
        let process = Process()
        process.executableURL = URL(filePath: CommandLine.arguments[1])
        process.arguments = ["--demo"]
        try process.run()
        defer { process.terminate() }
        let (_, pid) = try await processes(of: process, starting: true)
        guard let app = NSRunningApplication(processIdentifier: pid) else { throw Failure(detail: "Onset ended while starting") }
        NSApp.yieldActivation(to: app)
        guard app.activate() else { throw Failure(detail: "Cannot activate Onset while it starts") }
        for _ in 0..<60 where !hasWindow(pid) { try await Task.sleep(for: .milliseconds(50)) }
        guard hasWindow(pid) else { throw Failure(detail: "Onset came to the front without its workspace") }
        print("PASS switching to Onset while it starts opens the workspace")
    }

    private func checkReturn() async throws {
        let window = NSWindow(contentRect: NSRect(x: 80, y: 160, width: 350, height: 100), styleMask: [.titled], backing: .buffered, defer: false)
        let text = NSTextField(string: "Test insertion point")
        text.frame = NSRect(x: 20, y: 20, width: 300, height: 36)
        window.contentView?.addSubview(text)
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(text)
        defer { window.orderOut(nil) }
        try await Task.sleep(for: .milliseconds(300))
        guard let editor = text.currentEditor() else { throw Failure(detail: "Missing probe editor") }
        let caret = NSRange(location: 5, length: 0)
        editor.selectedRange = caret
        let process = Process()
        process.executableURL = URL(filePath: CommandLine.arguments[1])
        process.arguments = ["--demo", "--check-focus"]
        try process.run()
        defer { if process.isRunning { process.terminate() } }
        let (owner, pid) = try await processes(of: process)
        guard NSApp.isActive, !hasWindow(pid), let app = NSRunningApplication(processIdentifier: pid) else {
            throw Failure(detail: "The start opened a window or took focus")
        }
        // Between any two moments exactly one of the two processes has the Dock icon.
        let dock = Task {
            while !Task.isCancelled {
                guard app.activationPolicy == .regular, owner.activationPolicy == .accessory else { return false }
                try? await Task.sleep(for: .milliseconds(20))
            }
            return true
        }
        defer { dock.cancel() }
        NSApp.yieldActivation(to: app)
        guard app.activate() else { throw Failure(detail: "Cannot activate Onset") }
        for _ in 0..<60 {
            if NSWorkspace.shared.frontmostApplication?.processIdentifier == pid, hasWindow(pid) { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid, hasWindow(pid) else {
            throw Failure(detail: "Onset never took focus with a visible workspace")
        }
        guard NSWorkspace.shared.menuBarOwningApplication?.processIdentifier == pid else {
            throw Failure(detail: "The menu bar belongs to another process than the window")
        }
        print("PASS the process with the window has the menu bar")
        // The panel posts Command-W to its own key window half a second after it opens.
        for _ in 0..<50 {
            if !hasWindow(pid) { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        try await Task.sleep(for: .milliseconds(150))
        guard !hasWindow(pid), NSApp.isActive, NSWorkspace.shared.frontmostApplication == .current,
              window.isKeyWindow, window.firstResponder === editor, editor.selectedRange == caret else {
            throw Failure(detail: "Command-W did not return focus and the caret to the editor")
        }
        print("PASS Command-W returned focus and the caret to the editor")
        dock.cancel()
        guard await dock.value else { throw Failure(detail: "The Dock icon moved or went while the workspace opened and closed") }
        monitoring = true
        // The first image of the window process has the check's own flag, a later one has not.
        guard arguments(pid).contains("--check-focus") else { throw Failure(detail: "Cannot read the window process") }
        let deadline = ContinuousClock.now + .seconds(75)
        while arguments(pid).contains("--check-focus") && ContinuousClock.now < deadline {
            guard !lostFocus, !hasWindow(pid) else { throw Failure(detail: "Workspace reopened during idle") }
            try await Task.sleep(for: .milliseconds(200))
        }
        try await Task.sleep(for: .seconds(1))
        guard !lostFocus, NSApp.isActive, !owner.isTerminated, child(of: owner) == pid, !hasWindow(pid),
              arguments(pid).contains("--panels"), !arguments(pid).contains("--check-focus") else {
            throw Failure(detail: "The window process did not start over when idle, or reopened without a request")
        }
        monitoring = false
        guard let after = NSRunningApplication(processIdentifier: pid), after.activationPolicy == .regular,
              owner.activationPolicy == .accessory else { throw Failure(detail: "The Dock icon did not survive the fresh start") }
        print("PASS the window process started over without reopening, taking focus or losing the Dock icon")
        NSApp.yieldActivation(to: after)
        guard after.activate() else { throw Failure(detail: "Cannot activate Onset after its fresh start") }
        for _ in 0..<60 {
            if NSWorkspace.shared.frontmostApplication?.processIdentifier == pid, hasWindow(pid) { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        guard hasWindow(pid), NSWorkspace.shared.menuBarOwningApplication?.processIdentifier == pid else {
            throw Failure(detail: "Onset did not open after its fresh start")
        }
        print("PASS Command-Tab opens the workspace after the fresh start")
    }

    private func checkCrashAndQuit() async throws {
        let process = Process()
        process.executableURL = URL(filePath: CommandLine.arguments[1])
        process.arguments = ["--demo"]
        try process.run()
        defer { if process.isRunning { process.terminate() } }
        let (owner, first) = try await processes(of: process)
        kill(first, SIGKILL)
        var second = pid_t()
        for _ in 0..<60 {
            second = child(of: owner)
            if second > 0, second != first,
               NSRunningApplication(processIdentifier: second)?.activationPolicy == .regular { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        guard second != first, let app = NSRunningApplication(processIdentifier: second), app.activationPolicy == .regular,
              !owner.isTerminated, !hasWindow(second) else {
            throw Failure(detail: "The Dock icon did not come back after a crash")
        }
        print("PASS the Dock icon came back after the window process crashed")
        // The same request as Quit in the Dock menu. An app that is still starting refuses it.
        for _ in 0..<60 {
            if app.isFinishedLaunching, app.terminate() { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        for _ in 0..<60 {
            if !process.isRunning && app.isTerminated { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        guard !process.isRunning, app.isTerminated else { throw Failure(detail: "One quit did not end both processes") }
        print("PASS one quit ended both processes")
    }

    /// After three crashes in a minute the resident process holds the Dock icon, until a window process
    /// runs again.
    private func checkRepeatedCrash() async throws {
        let process = Process()
        process.executableURL = URL(filePath: CommandLine.arguments[1])
        process.arguments = ["--demo"]
        try process.run()
        defer { if process.isRunning { process.terminate() } }
        let (owner, first) = try await processes(of: process)
        var last = first
        kill(first, SIGKILL)
        for _ in 0..<2 {
            var next = pid_t()
            for _ in 0..<100 {
                next = child(of: owner)
                if next > 0, next != last { break }
                try await Task.sleep(for: .milliseconds(50))
            }
            guard next > 0, next != last else { throw Failure(detail: "The window process did not come back") }
            last = next
            kill(next, SIGKILL)
        }
        for _ in 0..<60 where owner.activationPolicy != .regular { try await Task.sleep(for: .milliseconds(50)) }
        guard owner.activationPolicy == .regular else { throw Failure(detail: "Nobody holds the Dock icon after three crashes") }
        // As a click on that Dock icon.
        let config = NSWorkspace.OpenConfiguration()
        config.activates = true
        guard let url = owner.bundleURL else { throw Failure(detail: "Onset has no bundle") }
        _ = try await NSWorkspace.shared.openApplication(at: url, configuration: config)
        var pid = pid_t()
        for _ in 0..<300 {
            pid = child(of: owner)
            if pid > 0, hasWindow(pid), owner.activationPolicy == .accessory { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        guard pid > 0, hasWindow(pid) else { throw Failure(detail: "Onset did not open after three crashes") }
        guard owner.activationPolicy == .accessory, NSRunningApplication(processIdentifier: pid)?.activationPolicy == .regular else {
            throw Failure(detail: "Onset is in the Dock twice")
        }
        print("PASS Onset is in the Dock once after repeated crashes")
    }

    /// The resident process and the window process, once both are up.
    /// The two processes. Unless `starting`, also waits until macOS has settled who owns the menu bar.
    private func processes(of process: Process, starting: Bool = false) async throws -> (NSRunningApplication, pid_t) {
        for _ in 0..<1000 {
            if let owner = NSRunningApplication(processIdentifier: process.processIdentifier) {
                let pid = child(of: owner)
                if pid > 0, NSRunningApplication(processIdentifier: pid)?.activationPolicy == .regular {
                    if !starting { try await Task.sleep(for: .milliseconds(500)) }
                    return (owner, pid)
                }
            }
            try await Task.sleep(for: .milliseconds(5))
        }
        throw Failure(detail: "Onset did not start with a Dock icon")
    }

    private func arguments(_ pid: pid_t) -> [String] {
        var name = [CTL_KERN, KERN_PROCARGS2, pid]
        var size = 0
        guard sysctl(&name, 3, nil, &size, nil, 0) == 0 else { return [] }
        var bytes = [UInt8](repeating: 0, count: size)
        guard sysctl(&name, 3, &bytes, &size, nil, 0) == 0 else { return [] }
        return bytes.dropFirst(4).split(separator: 0).map { String(decoding: $0, as: UTF8.self) }
    }

    private func child(of owner: NSRunningApplication) -> pid_t {
        var child = pid_t()
        _ = proc_listchildpids(owner.processIdentifier, &child, Int32(MemoryLayout<pid_t>.size))
        return child
    }

    private func hasWindow(_ pid: pid_t) -> Bool {
        let records = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
        return records.contains { record in
            guard record[kCGWindowOwnerPID as String] as? Int32 == pid,
                  let bounds = record[kCGWindowBounds as String] as? NSDictionary,
                  let frame = CGRect(dictionaryRepresentation: bounds) else { return false }
            return frame.height > 300
        }
    }

    private func checkLogin() async throws {
        let executable = URL(filePath: CommandLine.arguments[1])
        let url = executable.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let config = NSWorkspace.OpenConfiguration()
        config.createsNewApplicationInstance = true
        config.activates = false
        config.arguments = ["--demo"]
        config.environment = ProcessInfo.processInfo.environment
        let event = NSAppleEventDescriptor(eventClass: AEEventClass(kCoreEventClass), eventID: AEEventID(kAEOpenApplication),
                                           targetDescriptor: nil, returnID: AEReturnID(kAutoGenerateReturnID),
                                           transactionID: AETransactionID(kAnyTransactionID))
        event.setParam(NSAppleEventDescriptor(enumCode: keyAELaunchedAsLogInItem), forKeyword: keyAEPropData)
        config.appleEvent = event
        let owner = try await NSWorkspace.shared.openApplication(at: url, configuration: config)
        defer { owner.terminate() }
        var pid = pid_t()
        for _ in 0..<60 {
            pid = child(of: owner)
            if pid > 0, NSRunningApplication(processIdentifier: pid)?.activationPolicy == .regular { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        try await Task.sleep(for: .milliseconds(500))
        guard let app = NSRunningApplication(processIdentifier: pid), !hasWindow(pid), NSApp.isActive else {
            throw Failure(detail: "Login opened a workspace or took focus")
        }
        NSApp.yieldActivation(to: app)
        guard app.activate() else { throw Failure(detail: "Login activation failed") }
        try await Task.sleep(for: .milliseconds(800))
        guard app.isActive, !hasWindow(pid) else {
            throw Failure(detail: "Activation at login opened a workspace")
        }
        print("PASS login stayed silent through activation")

        // Give activation back as the foreground process exits. AppKit can activate
        // Onset before it reports the other process as terminated.
        config.appleEvent = nil
        config.activates = true
        config.arguments = ["--yield-on-exit", String(pid)]
        let foreground = try await NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: config)
        defer { if !foreground.isTerminated { foreground.terminate() } }
        for _ in 0..<30 {
            if foreground.isActive { break }
            try await Task.sleep(for: .milliseconds(30))
        }
        guard foreground.isActive else { throw Failure(detail: "Exit probe did not become active") }
        // A busy Mac can take seconds to end the probe. Wait for that, then give a wrong
        // reopen a full second to show itself.
        for _ in 0..<100 {
            if foreground.isTerminated && app.isActive { break }
            try await Task.sleep(for: .milliseconds(100))
        }
        guard foreground.isTerminated else { throw Failure(detail: "Exit probe did not quit") }
        guard app.isActive else { throw Failure(detail: "Onset did not become active after the foreground app quit") }
        try await Task.sleep(for: .seconds(1))
        guard !hasWindow(pid) else {
            throw Failure(detail: "Foreground app exit reopened the workspace")
        }
        print("PASS activation from a quitting app kept the workspace closed")
    }

    /// An update starts the new version this way when no window was open. The demo never opens one by
    /// itself, so this is the real app, with the home and pasteboard of this check.
    private func checkQuietRestart() async throws {
        let executable = URL(filePath: CommandLine.arguments[1])
        let url = executable.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let config = NSWorkspace.OpenConfiguration()
        config.createsNewApplicationInstance = true
        config.activates = false
        config.arguments = ["--quiet"]
        config.environment = ProcessInfo.processInfo.environment
        let owner = try await NSWorkspace.shared.openApplication(at: url, configuration: config)
        defer { owner.terminate() }
        var pid = pid_t()
        for _ in 0..<200 {
            pid = child(of: owner)
            if pid > 0, NSRunningApplication(processIdentifier: pid)?.activationPolicy == .regular { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        guard pid > 0 else { throw Failure(detail: "The quiet restart has no window process") }
        for _ in 0..<40 {
            guard !hasWindow(pid) else { throw Failure(detail: "A restart without a window opened one") }
            try await Task.sleep(for: .milliseconds(50))
        }
        print("PASS a restart after an update opens no window when none was open")
    }

    private func checkFocus() async throws {
        try await Task.sleep(for: .milliseconds(500))
        let host = NSViewController()
        host.view = NSView(frame: NSRect(x: 0, y: 0, width: 300, height: 72))
        field.frame = NSRect(x: 20, y: 20, width: 260, height: 32)
        host.view.addSubview(field)
        item.button?.title = "T"
        panel.contentViewController = host
        panel.behavior = .transient
        guard let button = item.button else { exit(1) }
        panel.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
        host.view.window?.makeKey()
        host.view.window?.makeFirstResponder(field)
        try await Task.sleep(for: .milliseconds(500))
        guard let window = panel.contentViewController?.view.window else {
            throw Failure(detail: "The probe window closed")
        }
        print("Probe app active", NSApp.isActive, "key window", window.isKeyWindow)
        window.makeFirstResponder(field)
        guard NSApp.isActive, window.isKeyWindow, let editor = field.currentEditor() else {
            throw Failure(detail: "The focus probe could not be activated")
        }
        let caret = NSRange(location: 5, length: 0)
        editor.selectedRange = caret
        monitoring = true
        let process = Process()
        process.executableURL = URL(filePath: CommandLine.arguments[1])
        process.arguments = ["--demo", "--record"]
        try process.run()
        defer { if process.isRunning { process.terminate() } }
        var widths: [Int] = []
        for _ in 0..<60 {
            try await Task.sleep(for: .milliseconds(100))
            guard process.isRunning, !lostFocus, NSApp.isActive, window.isKeyWindow,
                  window.firstResponder === editor, editor.selectedRange == caret else {
                throw Failure(detail: "The app exited or focus changed")
            }
            var child = pid_t()
            let count = proc_listchildpids(process.processIdentifier, &child, Int32(MemoryLayout<pid_t>.size))
            if count > 0, hasWindow(child) { throw Failure(detail: "Demo recording opened a window") }
            let records = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
                                                      kCGNullWindowID) as? [[String: Any]] ?? []
            let frames = records.compactMap { record -> CGRect? in
                guard record[kCGWindowOwnerPID as String] as? Int32 == process.processIdentifier,
                      let bounds = record[kCGWindowBounds as String] as? NSDictionary,
                      let frame = CGRect(dictionaryRepresentation: bounds),
                      frame.width > 100, frame.height == 64 else { return nil }
                return frame
            }
            let width = Int(frames.first?.width ?? 0)
            if widths.last != width {
                print("Visible Onset window", frames.first ?? .zero)
                widths.append(width)
            }
        }
        guard widths.filter({ $0 > 0 }) == [544], widths.last == 0 else {
            throw Failure(detail: "Expected one fixed width through capture and dismissal, saw \(widths)")
        }
    }
}
