// The app of step 0: `blood/proof/run.sh` builds it and says what each part shows.
import Foundation
import OnsetProof
import AppKit
import Synchronization

func expect(_ holds: Bool, _ what: String) {
    print(holds ? "ok   " : "FAIL ", what)
    if !holds { exit(1) }
}

func calls() throws {
    let before = threadCount()
    let ended = Atomic<Bool>(false)
    // The last callback takes a while, and quit has to wait for it.
    var short: Engine? = try Engine(event: { _ in Thread.sleep(forTimeInterval: 0.2); ended.store(true, ordering: .relaxed) })
    let during = threadCount()
    try short!.dictate(false)
    _ = try short!.history(HistoryQuery())
    short = nil
    expect(ended.load(ordering: .relaxed), "quit waits for the last callback")
    // The system still counts a thread for a moment after it was joined.
    let start = ContinuousClock.now
    while threadCount() > before, ContinuousClock.now - start < .seconds(1) { usleep(50) }
    expect(during == before + 2 && threadCount() == before, "threads before, with and after an engine: \(before), \(during), \(threadCount()), \(ContinuousClock.now - start) later")

    let levels = Atomic<Int>(0), offMain = Atomic<Bool>(false)
    let events = Mutex<[Event]>([])
    var engine: Engine? = try Engine(
        level: { rms, _ in if rms > 0 { levels.add(1, ordering: .relaxed) }; offMain.store(!Thread.isMainThread, ordering: .relaxed) },
        event: { event in events.withLock { $0.append(event) } })
    expect(try checked { onset_proof_retry_delay_secs(3) } == 900, "a number goes there and back")

    let all = try engine!.history(HistoryQuery())
    expect(all?.count == 1 && all?[0].finalText == "See you at five, Müller 🎙." && all?[0].app?.appName == "Mail", "a list of structs comes back")
    expect(try engine!.history(HistoryQuery(search: "nothing"))?.isEmpty == true, "an empty list is not a missing one")
    do {
        let _: [HistoryEntry]? = try ask("no query") { onset_proof_query_history(1, $0, $1, $2) }
        expect(false, "a wrong question is refused")
    } catch let refused as Refused<Failure> {
        expect(refused.reason.Io != nil, "a wrong question is refused: \(refused.reason.Io!.message)")
    }

    try engine!.dictate(true)
    Thread.sleep(forTimeInterval: 0.5)
    try engine!.dictate(false)
    let both = try engine!.history(HistoryQuery())
    if case .notPasted(.secureField)? = both?[1].status {} else { expect(false, "a case with fields") }
    Thread.sleep(forTimeInterval: 0.05)
    expect((10...17).contains(levels.load(ordering: .relaxed)) && offMain.load(ordering: .relaxed), "\(levels.load(ordering: .relaxed)) levels in half a second, from a thread of Blood")
    expect(events.withLock { $0.first?.DictationFinished?.entry.id } == "entry-2", "an event with a struct arrives")

    let began = ContinuousClock.now
    for _ in 0..<2_000 { _ = try engine!.history(HistoryQuery()) }
    print("      \((ContinuousClock.now - began) / 2_000) for a question with JSON both ways and a change of thread")
    DispatchQueue.concurrentPerform(iterations: 64) { _ in
        for _ in 0..<50 { expect2((try? engine!.history(HistoryQuery()))??.count == 2) }
    }
    expect(true, "64 callers at once")
    engine = nil
}

func expect2(_ holds: Bool) { if !holds { expect(false, "one of many callers") } }

func traps() throws {
    do {
        _ = try checked { onset_proof_trap(7) }
        expect(false, "a trap is seen")
    } catch { expect(true, "a trap ended the call and not the app: \(error.message)") }
    expect(try checked { onset_proof_trap(1) } == 2, "the next call works")

    let told = Mutex<String?>(nil)
    let engine = try Engine(ended: { trapped in told.withLock { $0 = trapped.message } })
    try engine.trap()
    expect(try engine.history(HistoryQuery()) == nil, "a question to an engine that trapped ends")
    Thread.sleep(forTimeInterval: 0.1)
    let message = told.withLock { $0 }
    expect(message != nil, "a trap in a thread of the engine reaches the app: \(message ?? "")")
}

func idle(_ seconds: Double) throws {
    let engine = try Engine()
    if CommandLine.arguments.contains("parts") { try parts(CommandLine.arguments.last!, false) }
    Thread.sleep(forTimeInterval: 0.2)
    let turns = try engine.turns(), before = switches()
    Thread.sleep(forTimeInterval: seconds)
    let after = switches()
    print("idle for \(Int(seconds)) s: \(try engine.turns() - turns) turns of the engine, \(after - before) wakeups of the process, \(threadCount()) threads")
}

struct Part: Decodable { let name: String; let result: String }

/// Each part of macOS once, from inside a Swift app.
func parts(_ url: String, _ listen: Bool) throws {
    let done: [Part] = try answer { reply in onset_proof_parts(url, url.utf8.count, listen, reply) }
    for part in done { print("     ", part.name.padding(toLength: 12, withPad: " ", startingAt: 0), part.result) }
    print("      \(threadCount()) threads")
}

struct Field: Decodable, Sendable { let role: String; let beforeCursor: String?; let secure: Bool; let micros: UInt64 }

/// Reads the text fields of this app itself, which needs no permission. The window stays behind all
/// others and takes no keyboard from anybody.
@MainActor func field() throws {
    NSApplication.shared.setActivationPolicy(.accessory)
    let frame = NSRect(x: -4000, y: 0, width: 300, height: 100)
    let window = NSWindow(contentRect: frame, styleMask: [.titled], backing: .buffered, defer: false)
    window.orderBack(nil)
    NSApplication.shared.finishLaunching()
    let text = NSTextView(frame: frame)
    window.contentView = text
    func read() throws -> Field? { try answer { onset_proof_field(getpid(), $0) } }
    guard try read() != nil else { return print("SKIPPED: macOS shows no window while the display is asleep or locked") }
    for (words, cursor, selected, before) in [
        ("The lamp is on.", 15, 0, "."), ("The lamp is on.", 0, 0, nil), ("The lamp is on.", 3, 5, nil), ("Lamp 💡", 7, 0, "💡"), ("One.\n", 5, 0, "\n"),
    ] as [(String, Int, Int, String?)] {
        text.string = words
        text.setSelectedRange(NSRange(location: cursor, length: selected))
        let found = try read()
        expect(found?.beforeCursor == before && found?.secure == false, "before the cursor at \(cursor) in \(words.debugDescription), \(found?.micros ?? 0) µs")
    }
    window.contentView = NSSecureTextField(frame: frame)
    expect(try read()?.secure == true, "a password field is known")
}

/// How often a thread of this process was given a processor.
func switches() -> Int32 {
    var info = proc_taskinfo()
    proc_pidinfo(getpid(), PROC_PIDTASKINFO, 0, &info, Int32(MemoryLayout<proc_taskinfo>.size))
    return info.pti_csw
}

func threadCount() -> Int {
    var info = proc_taskinfo()
    proc_pidinfo(getpid(), PROC_PIDTASKINFO, 0, &info, Int32(MemoryLayout<proc_taskinfo>.size))
    return Int(info.pti_threadnum)
}

setvbuf(stdout, nil, _IOLBF, 0)
switch CommandLine.arguments.dropFirst().first {
case "calls": try calls()
case "traps": try traps()
case "parts": try parts(CommandLine.arguments.dropFirst(2).first ?? "https://example.com", CommandLine.arguments.contains("listen"))
case "field": try MainActor.assumeIsolated { try field() }
case "idle": try idle(Double(CommandLine.arguments.dropFirst(2).first ?? "60")!)
default: print("calls | traps | parts [url] [listen] | field | idle [seconds] [parts url]")
}
