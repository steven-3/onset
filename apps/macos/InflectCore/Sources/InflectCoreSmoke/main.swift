import Foundation
import InflectCore

final class SmokeObserver: FfiEngineObserver, @unchecked Sendable {
    let errorReceived = DispatchSemaphore(value: 0)
    private let lock = NSLock()
    private var lastError: FfiError?

    var observedError: FfiError? {
        lock.lock()
        defer { lock.unlock() }
        return lastError
    }

    func onStatusChanged(status: FfiEngineStatus) {
        print("observer.status=\(status)")
    }

    func onAudioLevel(level: FfiAudioLevel) {
        print("observer.level=rms:\(level.rms),peak:\(level.peak)")
    }

    // Counts only. The words may be meant for a password field.
    func onPartialText(text: String) {
        print("observer.partial_chars=\(text.count)")
    }

    func onDictationFinished(entry: FfiHistoryEntry) {
        print("observer.finished_chars=\(entry.finalText.count)")
    }

    func onDictationUnsaved(entry: FfiHistoryEntry) {
        print("observer.unsaved=\(entry.status) chars=\(entry.finalText.count)")
    }

    func onStyleChosen(choice: FfiStyleChoice) {}
    func onWordLearned(word: FfiLearnedWord) {}

    func onDictationSaved(entry: FfiHistoryEntry) {
        print("observer.saved=\(entry.status) chars=\(entry.finalText.count)")
    }

    func onDownloadProgress(progress: FfiDownloadProgress) {
        print("observer.download=\(progress.modelId):\(progress.phase)")
    }

    func onError(error: FfiError) {
        lock.lock()
        lastError = error
        lock.unlock()
        print("observer.error=\(error)")
        errorReceived.signal()
    }
}

let tempDir = FileManager.default.temporaryDirectory
    .appendingPathComponent("inflect-swift-smoke-\(ProcessInfo.processInfo.processIdentifier)-\(UUID().uuidString)")
try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
defer {
    try? FileManager.default.removeItem(at: tempDir)
}

let handle = try InflectHandle(dataDir: tempDir.path)
let observer = SmokeObserver()
handle.setObserver(observer: observer)

let version = coreVersion()
let bundleId = appBundleId()
let status = handle.status()
var settings = handle.settings()
let modes = handle.listModes()
let presets = providerPresets()
let catalog = try handle.catalogModels()

print("core_version=\(version)")
print("app_bundle_id=\(bundleId)")
print("status=\(status)")
print("settings.mode=\(settings.mode)")
print("settings.hotkey=\(formatHotkeyBinding(binding: settings.hotkey)) (\(formatHotkeySymbols(binding: settings.hotkey)))")
print("settings.activation=\(settings.activation)")
print("settings.llm_timeout_ms=\(settings.llmTimeoutMs)")
print("settings.warm.unload_after_idle_secs=\(String(describing: settings.warm.unloadAfterIdleSecs))")
print("modes=\(modes.map { "\($0.id):\($0.polish)" }.joined(separator: ","))")
print("catalog_count=\(catalog.count)")
print("provider_presets=\(presets.map { "\($0.id):\($0.protocol)" }.joined(separator: ","))")

settings.sounds = false
try handle.updateSettings(settings: settings)
let reloaded = handle.settings()
precondition(reloaded.sounds == false, "expected updated settings to persist")
print("settings.sounds.after_update=\(reloaded.sounds)")

// Exercise Rust -> Swift observer callback bridge via missing-model dictation start.
do {
    try handle.beginDictation(trigger: .handsFree)
    preconditionFailure("expected NoModel error when starting dictation without a model")
} catch let err as FfiError {
    print("begin_dictation.caught=\(err)")
}
let waited = observer.errorReceived.wait(timeout: .now() + .seconds(2))
precondition(waited == .success, "expected observer.onError callback from Rust")

try handle.shutdown()
