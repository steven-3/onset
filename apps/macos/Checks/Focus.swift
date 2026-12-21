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
                        throw Failure(detail: "Missing Onset owner")
                    }
                    try await Task.sleep(for: .milliseconds(500))
                    NSApp.yieldActivation(to: owner)
                    owner.activate()
                    NSApp.terminate(nil)
                    return
                }
                try await checkFocus()
                print("PASS another app kept its key window, first responder and caret")
                monitoring = false
                panel.close()
                try await checkReturn()
                try await checkLogin()
                NSApp.terminate(nil)
            } catch {
                print("FAIL", error)
                exit(1)
            }
        }
    }
    struct Failure: Error { let detail: String }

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
        try await Task.sleep(for: .milliseconds(600))
        guard let owner = NSRunningApplication(processIdentifier: process.processIdentifier), NSApp.isActive else {
            throw Failure(detail: "Missing Dock owner or inactive probe")
        }
        NSApp.yieldActivation(to: owner)
        guard owner.activate() else { throw Failure(detail: "Cannot activate Dock owner") }
        var pid = pid_t()
        for _ in 0..<60 {
            pid = child(of: owner)
            if pid > 0, NSWorkspace.shared.frontmostApplication?.processIdentifier == pid, hasWindow(pid) { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        guard pid > 0, NSWorkspace.shared.frontmostApplication?.processIdentifier == pid, hasWindow(pid) else {
            throw Failure(detail: "Onset never took focus with a visible workspace")
        }
        // The panel posts Command-W to its own key window one second after launch.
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
        monitoring = true
        let deadline = ContinuousClock.now + .seconds(75)
        while child(of: owner) == pid && ContinuousClock.now < deadline {
            guard !lostFocus, !hasWindow(pid) else { throw Failure(detail: "Workspace reopened during idle") }
            try await Task.sleep(for: .milliseconds(200))
        }
        try await Task.sleep(for: .seconds(1))
        guard !lostFocus, NSApp.isActive, !owner.isTerminated, child(of: owner) == 0 else {
            throw Failure(detail: "The panel did not retire or reopened without a request")
        }
        monitoring = false
        print("PASS the panel retired without reopening or taking focus")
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
        try await Task.sleep(for: .milliseconds(500))
        guard child(of: owner) == 0 else { throw Failure(detail: "Login opened a workspace") }
        NSApp.yieldActivation(to: owner)
        guard owner.activate() else { throw Failure(detail: "Login activation failed") }
        try await Task.sleep(for: .milliseconds(800))
        guard owner.isActive, child(of: owner) == 0 else {
            throw Failure(detail: "Activation at login opened a workspace")
        }
        print("PASS login stayed silent through activation")

        // Give activation back as the foreground process exits. AppKit can activate
        // Onset before it reports the other process as terminated.
        config.appleEvent = nil
        config.activates = true
        config.arguments = ["--yield-on-exit", String(owner.processIdentifier)]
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
            if foreground.isTerminated && owner.isActive { break }
            try await Task.sleep(for: .milliseconds(100))
        }
        guard foreground.isTerminated else { throw Failure(detail: "Exit probe did not quit") }
        guard owner.isActive else { throw Failure(detail: "Onset did not become active after the foreground app quit") }
        try await Task.sleep(for: .seconds(1))
        guard child(of: owner) == 0 else {
            throw Failure(detail: "Foreground app exit reopened the workspace")
        }
        print("PASS activation from a quitting app kept the workspace closed")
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
            if count > 0 { throw Failure(detail: "Demo recording launched a child") }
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
