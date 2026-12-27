#if WALKTHROUGH
import AppKit

/// The processes this one has started, by the name they were called with: in the app with the Blood engine both model
/// helpers are one program.
func childProcesses() throws -> [(name: String, pid: pid_t)] {
    var pids = [pid_t](repeating: 0, count: 32)
    let count = pids.withUnsafeMutableBytes { proc_listchildpids(getpid(), $0.baseAddress, Int32($0.count)) }
    guard count >= 0 else { throw EngineFailure(message: "Cannot inspect child processes") }
    return pids.filter { $0 > 0 }.compactMap { pid in
        var name = [CTL_KERN, KERN_PROCARGS2, pid]
        var bytes = [UInt8](repeating: 0, count: 65536)
        var size = bytes.count
        // The number of arguments, the path of the program, zeros, and then the first argument.
        guard sysctl(&name, 3, &bytes, &size, nil, 0) == 0, size > 4 else { return nil }
        let first = bytes[4..<size].drop { $0 != 0 }.drop { $0 == 0 }.prefix { $0 != 0 }
        return (URL(filePath: String(decoding: first, as: UTF8.self)).lastPathComponent, pid)
    }
}

/// Many dictations one after the other, and what the app takes before, with the model loaded, and after them. The text
/// goes to the check's own clipboard and from there into a text field of a window of this app: no key is pressed.
///
///     Onset --verify-live --endurance 100     with INFLECT_HOME, INFLECT_AUDIO_WAV and INFLECT_CHECK_SECONDS
struct Endurance {
    let engine: any EngineClient

    func run(_ count: Int) async throws {
        let env = ProcessInfo.processInfo.environment
        guard engine is LiveEngineClient, env["INFLECT_HOME"]?.isEmpty == false, let wav = env["INFLECT_AUDIO_WAV"],
              FileManager.default.fileExists(atPath: wav), let seconds = env["INFLECT_CHECK_SECONDS"].flatMap(Double.init)
        else { throw EngineFailure(message: "Requires isolated live WAV input") }
        print("start_ms", Int(Date.now.timeIntervalSince(startOfProcess()) * 1000))

        var settings = engine.settings
        settings.paste = PasteBehavior(pasteAtCursor: false, restoreClipboard: false)
        settings.warm.unloadAfterIdleSecs = nil
        settings.speechModel = "cohere-transcribe-2.0-nano"
        try engine.updateSettings(settings)
        // The window process starts beside this one and settles.
        try await Task.sleep(for: .seconds(8))
        say("rest", try usage(getpid()))
        if let window = try childProcesses().first(where: { $0.name == ProcessInfo.processInfo.processName }) { say("window", try usage(window.pid)) }
        let before = try usage(getpid())
        try await Task.sleep(for: .seconds(20))
        let after = try usage(getpid())
        print("rest_20s wakeups", after.wakeups - before.wakeups, "cpu_ms", after.cpuMs - before.cpuMs)
        // With no dictations no model is loaded, so the run may stand beside other work.
        guard count > 0 else { return }

        let field = NSTextView(frame: CGRect(x: 0, y: 0, width: 400, height: 200))
        let window = NSWindow(contentRect: field.frame, styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = field
        defer { window.close() }

        let receive = engine.observer
        defer { engine.observer = receive }
        var finished: HistoryEntry?
        var failure: String?
        engine.observer = { event in
            receive?(event)
            if case .dictationFinished(let entry) = event { finished = entry }
            if case .error(let message) = event { failure = message }
        }
        var times: [String: [UInt64]] = [:]
        var texts: [String: Int] = [:]
        for turn in 1...count {
            (finished, failure) = (nil, nil)
            let copies = deliveryBoard.changeCount
            try engine.beginDictation(.hold)
            try await Task.sleep(for: .seconds(seconds))
            try engine.endDictation()
            let deadline = ContinuousClock.now + .seconds(40)
            while finished == nil, failure == nil, ContinuousClock.now < deadline { try await Task.sleep(for: .milliseconds(5)) }
            guard let entry = finished, failure == nil else { throw EngineFailure(message: failure ?? "Dictation \(turn) did not end") }
            guard deliveryBoard.changeCount != copies else { throw EngineFailure(message: "Dictation \(turn) was not delivered") }
            field.string = ""
            field.readSelection(from: deliveryBoard)
            guard !entry.finalText.isEmpty, field.string == entry.finalText else {
                throw EngineFailure(message: "The field has \(field.string), not \(entry.finalText)")
            }
            texts[entry.finalText, default: 0] += 1
            // The first one waits for the model.
            if turn > 1 {
                for (name, value) in [("release_to_text", entry.timings.releaseToInsertMs), ("speech", entry.timings.sttMs),
                                      ("clean_up", entry.timings.polishMs), ("deliver", entry.timings.deliverMs)] {
                    if let value { times[name, default: []].append(UInt64(value)) }
                }
            }
            if turn == 1 || turn == count {
                try await Task.sleep(for: .seconds(2))
                say("after_\(turn)", try usage(getpid()))
                for helper in try childProcesses() where helper.name != ProcessInfo.processInfo.processName {
                    say("\(helper.name)_after_\(turn)", try usage(helper.pid))
                }
            }
        }
        for (name, values) in times.sorted(by: { $0.key < $1.key }) {
            let sorted = values.sorted()
            print("\(name)_ms n", sorted.count, "middle", sorted[sorted.count / 2], "p95", sorted[min(sorted.count - 1, sorted.count * 95 / 100)],
                  "range", sorted[0], sorted[sorted.count - 1])
        }
        for (text, times) in texts.sorted(by: { $0.value > $1.value }) { print("text", times, text.debugDescription) }
        print("PASS \(count) dictations arrived in the text field")
    }

    private struct Usage { var kilobytes: UInt64, wakeups: UInt64, cpuMs: UInt64 }

    private func say(_ name: String, _ value: Usage) { print(name, "KB", value.kilobytes, "cpu_ms", value.cpuMs, "wakeups", value.wakeups) }

    private func usage(_ pid: pid_t) throws -> Usage {
        var info = rusage_info_v4()
        let result = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V4, $0) }
        }
        guard result == 0 else { throw EngineFailure(message: "Cannot measure process \(pid)") }
        var base = mach_timebase_info_data_t()
        mach_timebase_info(&base)
        let nanoseconds = (info.ri_user_time + info.ri_system_time) * UInt64(base.numer) / UInt64(base.denom)
        return Usage(kilobytes: info.ri_phys_footprint / 1024, wakeups: info.ri_pkg_idle_wkups + info.ri_interrupt_wkups, cpuMs: nanoseconds / 1_000_000)
    }

    private func startOfProcess() -> Date {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var name = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        sysctl(&name, 4, &info, &size, nil, 0)
        let start = info.kp_proc.p_starttime
        return Date(timeIntervalSince1970: Double(start.tv_sec) + Double(start.tv_usec) / 1e6)
    }
}
#endif
