#if WALKTHROUGH
import AppKit

// Measure what WindowServer reports, including process startup and view creation.
// A window must be on screen, nontransparent and the expected size.
struct Latency {
    let engine: any EngineClient
    let button: NSStatusBarButton
    let panelPID: () -> pid_t?

    func run() async throws {
        guard engine is LiveEngineClient, let home = getenv("INFLECT_HOME"), home.pointee != 0,
              getenv("INFLECT_AUDIO_WAV") != nil else { throw Failure("Requires isolated live WAV input") }
        try await Task.sleep(for: .milliseconds(500))
        if CommandLine.arguments.contains("--menu") {
            try await menu()
        } else {
            try await recording()
        }
    }

    private func recording() async throws {
        let receive = engine.observer
        defer { engine.observer = receive }
        var start: Double?
        var levels = 0
        engine.observer = { event in
            if case .statusChanged(.recording) = event { start = CACurrentMediaTime() }
            receive?(event)
            if case .audioLevel(let level) = event, level.rms > 0 { levels += 1 }
        }
        guard panelPID() == nil else { throw Failure("Panels already open") }
        // The first window list call in a process holds the main thread for 20 to 28 ms. Made
        // after the begin call, it kept the recording status waiting and this check timed
        // itself. Make it before the clock starts.
        _ = windows()
        let begin = CACurrentMediaTime()
        try engine.beginDictation(.hold)
        let returned = CACurrentMediaTime()
        let pid = try await window { $0.size == LayoutSize.strip }
        let end = CACurrentMediaTime()
        guard let start, engine.status == .recording(.hold) else { throw Failure("Missing recording") }
        try await Task.sleep(for: .milliseconds(450))
        try engine.cancelDictation()
        guard levels > 0 else { throw Failure("Missing audio levels") }
        // call_ms is the time inside the core's begin call. status_ms is the time until this
        // process hears that the core is recording. The pill is asked to show at that moment.
        print("pill_ms", (end - start) * 1000, "begin_ms", (end - begin) * 1000,
              "call_ms", (returned - begin) * 1000, "status_ms", (start - begin) * 1000,
              "owner", pid == getpid() ? "resident" : "panels", "levels", levels)
    }

    private func menu() async throws {
        var firstPID: pid_t?
        for label in ["cold_ms", "warm_ms"] {
            guard panelPID() == firstPID else { throw Failure("Unexpected panel lifetime") }
            let start = CACurrentMediaTime()
            button.sendAction(button.action!, to: button.target)
            let pid = try await window { $0.width >= 330 && $0.height > 300 }
            let end = CACurrentMediaTime()
            guard pid == panelPID() else { throw Failure("Unexpected popover owner") }
            print(label, (end - start) * 1000, "pid", pid)
            firstPID = pid
            try await Task.sleep(for: .milliseconds(450))
            guard let window = button.window, let screen = window.screen, let primary = NSScreen.screens.first,
                  let rect = windows().first(where: { $0.0 == pid && $0.1.height > 300 })?.1 else {
                throw Failure("Missing menu geometry")
            }
            let popup = CGRect(x: rect.minX, y: primary.frame.maxY - rect.maxY, width: rect.width, height: rect.height)
            let item = window.convertToScreen(button.convert(button.bounds, to: nil))
            print("item", item, "popup", popup, "visible", screen.visibleFrame)
            guard screen.visibleFrame.contains(popup), popup.maxY <= item.minY,
                  popup.minX <= item.midX, popup.maxX >= item.midX else {
                throw Failure("Menu crosses the menu bar, screen edge or misses the item")
            }
            button.sendAction(button.action!, to: button.target)
            try await Task.sleep(for: .milliseconds(1000))
            guard !windows().contains(where: { $0.0 == pid && $0.1.height > 300 }) else {
                throw Failure("Popover stayed open")
            }
        }
        if CommandLine.arguments.contains("--linger") {
            let start = CACurrentMediaTime()
            while panelPID() != nil && CACurrentMediaTime() - start < 70 {
                try await Task.sleep(for: .milliseconds(100))
            }
            guard panelPID() == nil else { throw Failure("Panels did not exit") }
            print("panels_exited", CACurrentMediaTime())
            try await Task.sleep(for: .seconds(2))
        }
    }

    private func window(matching matches: (CGRect) -> Bool) async throws -> pid_t {
        let deadline = ContinuousClock.now + .seconds(5)
        while ContinuousClock.now < deadline {
            if let record = windows().first(where: { matches($0.1) }) { return record.0 }
            try await Task.sleep(for: .microseconds(250))
        }
        throw Failure("Window never appeared")
    }

    private func windows() -> [(pid_t, CGRect)] {
        let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        let records = list as? [[String: Any]] ?? []
        return records.compactMap { record in
            guard let owner = record[kCGWindowOwnerPID as String] as? pid_t, owner == getpid() || owner == panelPID(),
                  let alpha = record[kCGWindowAlpha as String] as? Double, alpha > 0,
                  let bounds = record[kCGWindowBounds as String] as? NSDictionary,
                  let frame = CGRect(dictionaryRepresentation: bounds) else { return nil }
            return (owner, frame)
        }
    }

    private struct Failure: Error {
        let message: String
        init(_ message: String) { self.message = message }
    }
}
#endif
