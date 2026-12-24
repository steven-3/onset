#if WALKTHROUGH
import AppKit

extension Application {
    func verifyLive() async {
        do {
            guard let home = ProcessInfo.processInfo.environment["INFLECT_HOME"],
                  !home.isEmpty, !store.engine.isDemo else {
                throw Failure(detail: "Live check requires an isolated home and the Rust client")
            }
            try await Task.sleep(for: .milliseconds(600))
            try check(window?.isVisible == true, "live window visible")
            if CommandLine.arguments.contains("--idle") {
                window?.close()
                try check(window == nil && NSApp.activationPolicy() == .regular, "live window closed")
                return
            } else if CommandLine.arguments.contains("--catalog") {
                try await verifyCatalog()
            } else if CommandLine.arguments.contains("--relaunch") {
                try check(store.vocabulary.contains { $0.term == "AlpineCheck" && $0.heardAs == ["alpine check"] },
                          "vocabulary survived relaunch")
                try await verifyModes()
            } else if CommandLine.arguments.contains("--download") {
                try check(ProcessInfo.processInfo.environment["INFLECT_MODELS_DIR"] == home + "/models", "private download folder")
                try await verifyDownload()
            } else if CommandLine.arguments.contains("--update-now") {
                try await verifyUpdate()
            } else {
                throw Failure(detail: "Unknown live check")
            }
            try check(store.error == nil, store.error ?? "no app errors")
            NSApp.terminate(nil)
        } catch {
            FileHandle.standardError.write(Data("FAIL \(error)\n".utf8))
            exit(1)
        }
    }

    private func verifyCatalog() async throws {
        try await press("Models")
        try check(store.section == .models && !store.catalog.isEmpty, "Rust catalog loaded")
        let dir = URL(filePath: ProcessInfo.processInfo.environment["INFLECT_MODELS_DIR"]!)
        for model in store.catalog {
            guard case let .huggingFace(_, _, name) = model.source else { continue }
            let path = dir.appending(path: URL(filePath: name).lastPathComponent)
            let size = try? path.resourceValues(forKeys: [.fileSizeKey]).fileSize
            let expected = size.map { UInt64($0) == model.sizeBytes } ?? false
            let installed = store.installed.contains { $0.spec.id == model.id }
            try check(expected == installed, "\(model.id.value) installed=\(installed)")
        }
        try check(store.installed.contains { $0.spec.kind == .speech } &&
                  store.installed.contains { $0.spec.kind == .llm }, "shared speech and language models")
        try await press("Models")
        let verdict = try await store.engine.testConnection("local")
        try check(verdict == .works, "local provider returned \(verdict)")
        try await press("Vocabulary")
        try await press("Add a word")
        try check(window?.attachedSheet != nil, "vocabulary editor open")
        try await fill("Preferred spelling", "AlpineCheck")
        try await fill("Mishearing 1", "alpine check")
        try await press("Add word")
        try check(store.vocabulary.contains { $0.term == "AlpineCheck" }, "saved through word editor")
    }

    private func fill(_ label: String, _ text: String) async throws {
        try await press(label)
        guard let editor = (window?.attachedSheet ?? window)?.firstResponder as? NSTextView else {
            throw Failure(detail: "Missing text editor for " + label)
        }
        editor.insertText(text, replacementRange: editor.selectedRange())
        try await Task.sleep(for: .milliseconds(150))
    }

    private func verifyModes() async throws {
        try await press("Modes")
        let mode = Mode(name: "Alpine mode", kind: .custom(instructions: "Use short sentences."), polish: .llm("local"))
        try check(store.perform { try $0.createMode(mode) } && store.settings.modes.contains(mode), "custom mode created")
        guard var languageModel = store.installed.map(\.spec).first(where: { $0.kind == .llm }) else { throw Failure(detail: "No language model available") }
        languageModel.recommended = false
        store.useLanguageModel(languageModel)
        try check(store.settings.providers.contains { $0.id == "local" } && store.languageModel?.id == languageModel.id, "explicit local model saved")
        languageModel.recommended = true
        store.useLanguageModel(languageModel)
        try check(store.settings.modes.contains(mode)
                  && !store.settings.providers.contains(where: { $0.id == "local" }), "automatic choice preserved mode routing")
        try check(store.perform { try $0.deleteMode(mode.id) } && !store.settings.modes.contains(mode), "custom mode deleted")
        let output = try await store.preview("um hello alpine check", mode: "clean")
        try check(output.text.contains("AlpineCheck") && !output.text.lowercased().contains("um "),
                  "clean mode preview: \(output.text)")
    }

    /// Installs the update that the local feed in `ONSET_UPDATE_FEED_URL` offers. A good one ends this
    /// process, so the caller checks the new version.
    private func verifyUpdate() async throws {
        checkForUpdates()
        let deadline = ContinuousClock.now + .seconds(20)
        while ContinuousClock.now < deadline {
            if case .ready = store.updateState { break }
            if case .failed = store.updateState { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        guard case .ready = store.updateState else { throw Failure(detail: store.updateState.line) }
        print("PASS", store.updateState.line)
        store.restartToUpdate()
        try await Task.sleep(for: .seconds(20))
        throw Failure(detail: "Still running: " + store.updateState.line)
    }

    private func verifyDownload() async throws {
        try await press("Models")
        let link = "https://huggingface.co/ggml-org/tiny-llamas/resolve/main/stories260K.gguf"
        let candidates = try await store.engine.lookup(link)
        try check(candidates.count == 1, "file link resolved")
        let spec = try await store.engine.inspect(candidates[0], kind: .llm)
        try check(spec.kind == .llm && spec.sizeBytes > 0 && spec.sizeBytes < 5_000_000, "small language model")
        try check(store.perform { try $0.download(spec) }, "download started")
        let deadline = ContinuousClock.now + .seconds(90)
        while !store.installed.contains(where: { $0.spec.id == spec.id }) && ContinuousClock.now < deadline {
            if case .failed(let message) = store.progress[spec.id]?.phase { throw Failure(detail: message) }
            try await Task.sleep(for: .milliseconds(100))
        }
        guard let file = store.installed.first(where: { $0.spec.id == spec.id }) else {
            throw Failure(detail: "Model did not finish")
        }
        let bytes = try Data(contentsOf: URL(filePath: file.path))
        try check(bytes.starts(with: "GGUF".utf8) && bytes.count == spec.sizeBytes, "downloaded \(bytes.count) GGUF bytes")
        try check(store.perform { try $0.deleteModel(spec.id) } && !FileManager.default.fileExists(atPath: file.path)
                  && !store.installed.contains(where: { $0.spec.id == spec.id }), "download removed")
    }
}
#endif
