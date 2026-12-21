#if WALKTHROUGH
import AppKit

struct DictationCheck {
    let engine: any EngineClient
    let button: NSStatusBarButton
    let launchedPanels: () -> Bool
    let state: () -> PillState?

    func run() async throws {
        let env = ProcessInfo.processInfo.environment
        guard engine is LiveEngineClient, let home = env["INFLECT_HOME"], !home.isEmpty,
              let clipboardVersion = env["INFLECT_CHECK_CLIPBOARD_VERSION"].flatMap(Int.init),
              let wav = env["INFLECT_AUDIO_WAV"], FileManager.default.fileExists(atPath: wav),
              let duration = env["INFLECT_CHECK_SECONDS"].flatMap(Double.init)
        else { throw EngineFailure(message: "Requires isolated live WAV input") }

        var settings = engine.settings
        settings.paste = PasteBehavior(pasteAtCursor: false, restoreClipboard: false)
        settings.warm.unloadAfterIdleSecs = 3
        settings.speechModel = "cohere-transcribe-2.0-nano"
        let vocabulary = wav.hasSuffix("vocab-notesector.wav")
        if vocabulary {
            try engine.createWord(VocabEntry(term: "NoteSector", heardAs: ["note secret"]))
            let preview = try await engine.polish("open note secret", mode: settings.mode)
            try check(preview.text.contains("NoteSector"), "note secret becomes NoteSector in live cleanup")
        } else {
            guard let index = settings.modes.firstIndex(where: { $0.id == settings.mode }) else {
                throw EngineFailure(message: "Missing active mode")
            }
            settings.modes[index].polish = .llm("local")
            try engine.updateMode(settings.modes[index])
        }
        try engine.updateSettings(settings)
        try check(!engine.settings.paste.pasteAtCursor && engine.settings.warm.unloadAfterIdleSecs == 3,
                  "clipboard only, 3 s idle policy")
        let receive = engine.observer
        defer { engine.observer = receive }
        var stages: [String] = []
        var failure: String?
        var entry: HistoryEntry?
        var levels = Set<Float>()
        var trace = Envelope()
        var processingStarted: ContinuousClock.Instant?
        var processingEnded: ContinuousClock.Instant?
        var workingGlyph = false
        var started = CACurrentMediaTime()
        var partials: [Int] = []
        func observeWindow() {
            let stage: String
            let label: String
            switch state() {
            case .listening: stage = "listening"; label = "Listening"
            case .working: stage = "working"; label = "Working"
            case .inserted(.clipboard, let style):
                stage = "inserted"
                label = (style.map { $0.name + " · " } ?? "") + "Copied to clipboard"
            default: return
            }
            guard button.window?.isVisible == true, button.image?.isTemplate == true,
                  button.toolTip == "Onset · " + label,
                  button.image?.accessibilityDescription == label,
                  NSApp.windows.contains(where: {
                      $0.isVisible && !$0.canBecomeKey && !$0.canBecomeMain && ($0.contentView as? PillView)?.state == state()
                  }) else {
                failure = "Missing visible status glyph or pill at " + stage
                return
            }
            if stages.last != stage {
                stages.append(stage)
                print("glyph + resident pill", stage, label)
            }
        }
        engine.observer = { event in
            receive?(event)
            switch event {
            case .audioLevel(let value):
                levels.insert(value.rms)
                trace.append(value.rms, at: CACurrentMediaTime())
            case .error(let message): failure = message
            case .statusChanged(.transcribing), .statusChanged(.polishing), .statusChanged(.delivering):
                if processingStarted == nil { processingStarted = .now }
                workingGlyph = workingGlyph || (button.window?.isVisible == true && button.image?.isTemplate == true &&
                    button.image?.accessibilityDescription == "Working" && button.toolTip == "Onset · Working")
                if case .working = state() { observeWindow() }
            case .dictationFinished(let value):
                processingEnded = .now
                entry = value
                observeWindow()
            case .statusChanged(.recording):
                started = CACurrentMediaTime()
                observeWindow()
            case .partialText(let text):
                if !text.isEmpty, case .listening = state() {
                    let expected = RecordingPill.preview(text)
                    guard NSApp.windows.contains(where: {
                        $0.isVisible && $0.contentView is PillView && $0.contentView?.accessibilityValue() as? String == expected
                    }) else {
                        failure = "Partial text did not reach the visible recording bar"
                        return
                    }
                    partials.append(Int((CACurrentMediaTime() - started) * 1000))
                }
            default: break
            }
        }
        var workers = Set<String>()
        try engine.beginDictation(.hold)
        let release = ContinuousClock.now + .seconds(duration + 0.15)
        while ContinuousClock.now < release && failure == nil {
            workers.formUnion(try children())
            try await Task.sleep(for: .milliseconds(50))
        }
        if deliveryBoard.changeCount != clipboardVersion {
            try engine.cancelDictation()
            throw EngineFailure(message: "Clipboard changed while recording")
        }
        try check(engine.status == .recording(.hold), "recording active at explicit release")
        print("Live partials before release, ms", partials)
        // A continuous clip need not yield a preview. This recording has pauses
        // between clauses, so the speaker should see words well before release.
        if wav.hasSuffix("pause_12s.wav") {
            try check(partials.contains { $0 < Int((duration - 1) * 1000) }, "live words between spoken clauses")
        }
        try engine.endDictation()
        let deadline = ContinuousClock.now + .seconds(30)
        while entry == nil && failure == nil && ContinuousClock.now < deadline {
            workers.formUnion(try children())
            if case .working = state() { observeWindow() }
            try await Task.sleep(for: .milliseconds(20))
        }
        guard let entry else { throw EngineFailure(message: failure ?? "No finished dictation") }
        let board = deliveryBoard
        let version = board.changeCount
        try check(version != clipboardVersion && board.string(forType: .string) == entry.finalText &&
                  version == board.changeCount, "clipboard matches delivered text")
        try String(version).write(to: URL(filePath: home).appending(path: "delivered-version"),
                                  atomically: true, encoding: .utf8)
        if let failure { throw EngineFailure(message: failure) }
        guard let processingStarted, let processingEnded, workingGlyph else {
            throw EngineFailure(message: "Missing processing event or menu glyph")
        }
        let processing = processingStarted.duration(to: processingEnded)
        print("Processing on main actor", processing, "visible stages", stages)
        // A fast result cancels the pending 150 ms stage. Verify the glyph in both paths. The stage
        // is drawn a frame or more after its delay, so a result just past 150 ms can still skip it.
        let skipped = processing < RecordingPill.processingDelay + .milliseconds(50)
            && stages == ["listening", "inserted"]
        let ordered = stages == ["listening", "working", "inserted"] || skipped
        let style = entry.style.flatMap { $0.appChanged ? nil : $0.style }
        try check(ordered && state() == .inserted(.clipboard, style: style) && levels.count > 5,
                  "ordered states, \(levels.count) distinct live levels")
        print("model", entry.model.value, "raw", entry.rawText)
        print("final", entry.finalText)
        if vocabulary {
            try check(entry.finalText.contains("NoteSector") && (try engine.vocabulary).contains {
                $0.term == "NoteSector" && $0.heardAs == ["note secret"]
            }, "NoteSector vocabulary")
        }
        let store = Store(engine)
        engine.observer = receive
        guard let saved = store.history.first, saved.id == entry.id, saved.finalText == entry.finalText,
              saved.audioMs > 0, let firstSample = saved.timings.keyDownToFirstSampleMs,
              let stt = saved.timings.sttMs, let polish = saved.timings.polishMs,
              let delivery = saved.timings.deliverMs, let total = saved.timings.releaseToInsertMs
        else { throw EngineFailure(message: "History data missing transcript or timing") }
        if let path = env["INFLECT_CHECK_TAKE"] {
            let sample = CaptureSample(levels: trace.levels, audioMs: saved.audioMs, latency: total,
                                       text: saved.finalText, rawText: saved.rawText, source: saved.app?.isSecureField == true ? nil : saved.app)
            try JSONEncoder().encode(sample).write(to: URL(filePath: path), options: .atomic)
        }
        print("PASS History screen data, ms audio", saved.audioMs, "stt", stt, "polish", polish,
              "deliver", delivery, "release to insert", total, "key down to first sample", firstSample)
        try check(workers.contains("inflect-stt-worker") && (vocabulary || workers.contains("inflect-llm-worker")),
                  "embedded helpers observed \(workers.sorted())")
        try await Task.sleep(for: .seconds(3))
        let idle = ContinuousClock.now + .seconds(6)
        while try !children().isEmpty && ContinuousClock.now < idle {
            try await Task.sleep(for: .milliseconds(100))
        }
        try check(try children().isEmpty, "idle, both helpers gone")
        try check(!launchedPanels(), "zero panels launches throughout dictation")
    }

    private func check(_ ok: Bool, _ message: String) throws {
        if !ok { throw EngineFailure(message: message) }
        print("PASS", message)
    }

    private func children() throws -> Set<String> {
        var pids = [pid_t](repeating: 0, count: 32)
        let count = pids.withUnsafeMutableBytes { proc_listchildpids(getpid(), $0.baseAddress, Int32($0.count)) }
        guard count >= 0 else { throw EngineFailure(message: "Cannot inspect child processes") }
        var names = Set<String>()
        for pid in pids where pid > 0 {
            var path = [UInt8](repeating: 0, count: 4096)
            let length = proc_pidpath(pid, &path, UInt32(path.count))
            guard length > 0 else { continue }
            let file = String(decoding: path.prefix(Int(length)), as: UTF8.self)
            if file.contains("/Contents/Helpers/") { names.insert(URL(filePath: file).lastPathComponent) }
        }
        return names
    }
}
#endif
