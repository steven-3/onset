import AppKit
import Foundation
import InflectCore
import Security

nonisolated struct BuildInfo: Equatable, Codable, Sendable {
    var version: String
    var build: UInt64
    var channel: BuildChannel
    var isDev: Bool

    init(_ value: FfiBuildInfo) {
        version = value.version
        build = value.build
        channel = value.channel
        isDev = value.isDev
    }

    init(version: String, build: UInt64, channel: BuildChannel, isDev: Bool) {
        self.version = version
        self.build = build
        self.channel = channel
        self.isDev = isDev
    }

    var channelLabel: String {
        switch channel {
        case .stable: "Stable"
        case .nightly: "Nightly"
        case .dev: "Development"
        }
    }

    var summary: String {
        if isDev { return "\(version) (Development)" }
        return "\(version) (\(channelLabel) · build \(build))"
    }
}

nonisolated struct StagedUpdate: Equatable, Codable, Sendable {
    var channel: UpdateChannel
    var version: String
    var build: UInt64
    var commit: String
    var notesUrl: String
    var assetPath: String
    var size: UInt64
    var sha256: String

    init(_ value: FfiStagedUpdate) {
        channel = value.channel
        version = value.version
        build = value.build
        commit = value.commit
        notesUrl = value.notesUrl
        assetPath = value.assetPath
        size = value.size
        sha256 = value.sha256
    }

    init(
        channel: UpdateChannel,
        version: String,
        build: UInt64,
        commit: String,
        notesUrl: String,
        assetPath: String,
        size: UInt64,
        sha256: String
    ) {
        self.channel = channel
        self.version = version
        self.build = build
        self.commit = commit
        self.notesUrl = notesUrl
        self.assetPath = assetPath
        self.size = size
        self.sha256 = sha256
    }
}

nonisolated enum UpdateState: Equatable, Codable, Sendable {
    case idle
    case checking
    case upToDate
    case downloading(version: String)
    case ready(StagedUpdate)
    case applying(version: String)
    case unsupportedSchema(schema: UInt32, releasesUrl: String)
    case failed(message: String, releasesUrl: String)
}

nonisolated enum MacUpdateError: LocalizedError {
    case notAnAppBundle(String)
    case bundleDirectoryNotWritable(String)
    case unpackFailed(String)
    case missingAppInArchive
    case invalidCodeSignature(String)
    case untrustedCodeSignature(OSStatus)
    case swapFailed(String)

    var errorDescription: String? {
        switch self {
        case .notAnAppBundle(let path):
            "Onset is not running from an app bundle (\(path)). Download the update from GitHub Releases."
        case .bundleDirectoryNotWritable(let dir):
            "Onset cannot update itself because \(dir) is not writable. Move Onset to a writable folder or download the update from GitHub Releases."
        case .unpackFailed(let detail):
            "Could not unpack the downloaded update: \(detail)"
        case .missingAppInArchive:
            "The downloaded update archive does not contain Onset.app."
        case .invalidCodeSignature(let detail):
            "The downloaded update failed code signature verification: \(detail)"
        case .untrustedCodeSignature(let status):
            "The downloaded update is not signed by the same identity as this app (OSStatus \(status))."
        case .swapFailed(let detail):
            "Could not replace Onset.app (\(detail)). The previous version was kept."
        }
    }
}

/// Platform-specific Mac apply step: unpacks with `ditto`, verifies strict signature and the
/// running app's designated requirement, swaps the bundle with a rollback copy, and relaunches.
nonisolated enum MacBundleApplier {
    static func rollbackBundleURL(updatesRoot: URL) -> URL {
        updatesRoot.appending(path: "rollback/Onset.app", directoryHint: .isDirectory)
    }

    static func unpackedDirectoryURL(updatesRoot: URL) -> URL {
        updatesRoot.appending(path: "unpacked", directoryHint: .isDirectory)
    }

    static func ensureBundleParentWritable(_ targetBundle: URL) throws {
        guard targetBundle.pathExtension == "app" else {
            throw MacUpdateError.notAnAppBundle(targetBundle.path)
        }
        if targetBundle.path.contains("/AppTranslocation/") {
            throw MacUpdateError.bundleDirectoryNotWritable(targetBundle.deletingLastPathComponent().path)
        }
        let parent = targetBundle.deletingLastPathComponent()
        let probe = parent.appending(path: ".onset-update-probe-\(UUID().uuidString)")
        do {
            try Data().write(to: probe, options: .atomic)
            try FileManager.default.removeItem(at: probe)
        } catch {
            throw MacUpdateError.bundleDirectoryNotWritable(parent.path)
        }
    }

    /// Unpacks the verified zip into `<updatesRoot>/unpacked` and validates that the embedded
    /// `Onset.app` passes `codesign --verify --deep --strict` and satisfies the running app's
    /// designated code requirement. Refused bundles and zips are deleted immediately.
    static func unpackAndVerify(
        zipPath: String,
        updatesRoot: URL,
        targetBundle: URL
    ) throws -> URL {
        try ensureBundleParentWritable(targetBundle)
        let fm = FileManager.default
        let unpackedDir = unpackedDirectoryURL(updatesRoot: updatesRoot)
        let zipURL = URL(filePath: zipPath)

        try? fm.removeItem(at: unpackedDir)
        try fm.createDirectory(at: unpackedDir, withIntermediateDirectories: true)

        func rejectAndCleanup(_ error: Error) -> Error {
            try? fm.removeItem(at: unpackedDir)
            try? fm.removeItem(at: zipURL)
            return error
        }

        let ditto = runTool("/usr/bin/ditto", arguments: ["-x", "-k", zipPath, unpackedDir.path])
        guard ditto.status == 0 else {
            throw rejectAndCleanup(MacUpdateError.unpackFailed(ditto.stderr.isEmpty ? "exit \(ditto.status)" : ditto.stderr))
        }

        let candidate = unpackedDir.appending(path: "Onset.app", directoryHint: .isDirectory)
        guard let values = try? candidate.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey]),
              values.isDirectory == true, values.isSymbolicLink != true
        else {
            throw rejectAndCleanup(MacUpdateError.missingAppInArchive)
        }

        let verify = runTool("/usr/bin/codesign", arguments: ["--verify", "--deep", "--strict", candidate.path])
        guard verify.status == 0 else {
            throw rejectAndCleanup(MacUpdateError.invalidCodeSignature(verify.stderr.isEmpty ? "exit \(verify.status)" : verify.stderr))
        }

        do {
            try verifyDesignatedRequirement(candidateApp: candidate)
        } catch {
            throw rejectAndCleanup(error)
        }

        return candidate
    }

    static func verifyDesignatedRequirement(candidateApp: URL) throws {
        var selfCode: SecCode?
        let selfStatus = SecCodeCopySelf([], &selfCode)
        guard selfStatus == errSecSuccess, let selfCode else {
            throw MacUpdateError.untrustedCodeSignature(selfStatus)
        }
        var selfStatic: SecStaticCode?
        let staticStatus = SecCodeCopyStaticCode(selfCode, [], &selfStatic)
        guard staticStatus == errSecSuccess, let selfStatic else {
            throw MacUpdateError.untrustedCodeSignature(staticStatus)
        }
        var requirement: SecRequirement?
        let reqStatus = SecCodeCopyDesignatedRequirement(selfStatic, [], &requirement)
        guard reqStatus == errSecSuccess, let requirement else {
            throw MacUpdateError.untrustedCodeSignature(reqStatus)
        }

        var candidateCode: SecStaticCode?
        let candStatus = SecStaticCodeCreateWithPath(candidateApp as CFURL, [], &candidateCode)
        guard candStatus == errSecSuccess, let candidateCode else {
            throw MacUpdateError.untrustedCodeSignature(candStatus)
        }

        let flags = SecCSFlags(rawValue: kSecCSCheckAllArchitectures | kSecCSStrictValidate | kSecCSCheckNestedCode)
        let validity = SecStaticCodeCheckValidity(candidateCode, flags, requirement)
        guard validity == errSecSuccess else {
            throw MacUpdateError.untrustedCodeSignature(validity)
        }
    }

    /// Moves `targetBundle` into `<updatesRoot>/rollback/Onset.app` and moves `candidateApp` into
    /// `targetBundle`. On failure, restores `targetBundle` from the rollback copy.
    static func swapBundles(
        candidateApp: URL,
        targetBundle: URL,
        updatesRoot: URL,
        stagedZipPath: String
    ) throws -> URL {
        let fm = FileManager.default
        let rollbackApp = rollbackBundleURL(updatesRoot: updatesRoot)
        let rollbackDir = rollbackApp.deletingLastPathComponent()
        try fm.createDirectory(at: rollbackDir, withIntermediateDirectories: true)
        if fm.fileExists(atPath: rollbackApp.path) {
            try fm.removeItem(at: rollbackApp)
        }

        do {
            try fm.moveItem(at: targetBundle, to: rollbackApp)
        } catch {
            try? fm.removeItem(at: unpackedDirectoryURL(updatesRoot: updatesRoot))
            throw MacUpdateError.swapFailed("could not move current bundle aside: \(error.localizedDescription)")
        }

        do {
            try fm.moveItem(at: candidateApp, to: targetBundle)
        } catch {
            // Put the old bundle back if moving the new one into place fails.
            try? fm.moveItem(at: rollbackApp, to: targetBundle)
            try? fm.removeItem(at: unpackedDirectoryURL(updatesRoot: updatesRoot))
            throw MacUpdateError.swapFailed("could not move new bundle into place: \(error.localizedDescription)")
        }

        try? fm.removeItem(at: unpackedDirectoryURL(updatesRoot: updatesRoot))
        try? fm.removeItem(atPath: stagedZipPath)
        return rollbackApp
    }

    /// Removes the rollback copy once a newer bundle has started cleanly.
    static func cleanupRollbackIfUpdated(updatesRoot: URL, runningBundle: URL = Bundle.main.bundleURL) {
        let fm = FileManager.default
        let rollbackApp = rollbackBundleURL(updatesRoot: updatesRoot)
        guard fm.fileExists(atPath: rollbackApp.path) else { return }
        let runningVersion = bundleVersion(at: runningBundle)
        let rollbackVersion = bundleVersion(at: rollbackApp)
        guard let runningVersion, runningVersion != rollbackVersion else { return }
        try? fm.removeItem(at: rollbackApp.deletingLastPathComponent())
    }

    static func bundleVersion(at bundleURL: URL) -> String? {
        let plistURL = bundleURL.appending(path: "Contents/Info.plist")
        guard let data = try? Data(contentsOf: plistURL),
              let dict = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any]
        else { return nil }
        return dict["CFBundleVersion"] as? String
    }

    /// Spawns a short detached helper that waits for both the owner and panel processes to exit,
    /// then opens the updated bundle preserving any isolation environment variables.
    static func spawnRelauncher(
        bundleURL: URL,
        ownerPID: pid_t,
        panelPID: pid_t?,
        extraArgs: [String] = []
    ) throws {
        let script = """
        owner="$ONSET_RELAUNCH_OWNER_PID"
        panel="$ONSET_RELAUNCH_PANEL_PID"
        i=0
        while [ "$i" -lt 100 ]; do
            alive=0
            if [ -n "$owner" ] && kill -0 "$owner" 2>/dev/null; then alive=1; fi
            if [ -n "$panel" ] && [ "$panel" != "0" ] && kill -0 "$panel" 2>/dev/null; then alive=1; fi
            if [ "$alive" -eq 0 ]; then break; fi
            sleep 0.1
            i=$((i + 1))
        done
        set -- -n
        if [ -n "${INFLECT_HOME:-}" ]; then set -- "$@" --env "INFLECT_HOME=$INFLECT_HOME"; fi
        if [ -n "${INFLECT_PASTEBOARD:-}" ]; then set -- "$@" --env "INFLECT_PASTEBOARD=$INFLECT_PASTEBOARD"; fi
        if [ -n "${INFLECT_MODELS_DIR:-}" ]; then set -- "$@" --env "INFLECT_MODELS_DIR=$INFLECT_MODELS_DIR"; fi
        set -- "$@" "$ONSET_RELAUNCH_BUNDLE"
        if [ "$#" -gt 0 ] && [ -n "${ONSET_RELAUNCH_EXTRA_ARG1:-}" ]; then
            set -- "$@" --args "$ONSET_RELAUNCH_EXTRA_ARG1"
            if [ -n "${ONSET_RELAUNCH_EXTRA_ARG2:-}" ]; then
                set -- "$@" "$ONSET_RELAUNCH_EXTRA_ARG2"
            fi
        fi
        exec /usr/bin/open "$@"
        """

        let process = Process()
        process.executableURL = URL(filePath: "/bin/sh")
        process.arguments = ["-c", script]
        var env = ProcessInfo.processInfo.environment
        env["ONSET_RELAUNCH_BUNDLE"] = bundleURL.path
        env["ONSET_RELAUNCH_OWNER_PID"] = String(ownerPID)
        env["ONSET_RELAUNCH_PANEL_PID"] = String(panelPID ?? 0)
        env.removeValue(forKey: "ONSET_RELAUNCH_EXTRA_ARG1")
        env.removeValue(forKey: "ONSET_RELAUNCH_EXTRA_ARG2")
        if extraArgs.count >= 1 { env["ONSET_RELAUNCH_EXTRA_ARG1"] = extraArgs[0] }
        if extraArgs.count >= 2 { env["ONSET_RELAUNCH_EXTRA_ARG2"] = extraArgs[1] }
        process.environment = env
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
    }

    private static func runTool(_ path: String, arguments: [String]) -> (status: Int32, stderr: String) {
        let process = Process()
        process.executableURL = URL(filePath: path)
        process.arguments = arguments
        let stderr = Pipe()
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = stderr
        do {
            try process.run()
            let errData = stderr.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            let errText = String(decoding: errData, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            return (process.terminationStatus, errText)
        } catch {
            return (1, error.localizedDescription)
        }
    }
}

/// Schedules background update checks, downloads verified assets at background priority, and
/// coordinates the Mac apply step while never interrupting an active dictation.
@MainActor final class UpdateCoordinator {
    typealias CheckFn = @Sendable (UpdateChannel) throws -> FfiUpdateCheckOutcome
    typealias DownloadFn = @Sendable (FfiAvailableUpdate, String) throws -> FfiStagedUpdate

    static let defaultInitialDelay: Duration = .seconds(15)
    static let defaultDailyInterval: Duration = .seconds(86_400)
    static let defaultDictationRetryDelay: Duration = .seconds(5)
    static let defaultRollbackCleanupDelay: Duration = .seconds(30)

    private(set) var state: UpdateState = .idle
    private(set) var deferredCheckCount = 0
    private(set) var checkCallCount = 0

    let buildInfo: BuildInfo
    private let currentStatus: () -> EngineStatus
    private let currentSettings: () -> UpdateSettings
    private let updatesRoot: () throws -> URL
    private let checkFn: CheckFn
    private let downloadFn: DownloadFn
    private let onStateChange: (UpdateState) -> Void
    private let onLog: (String) -> Void
    private let initialDelay: Duration
    private let dailyInterval: Duration
    private let dictationRetryDelay: Duration

    private var scheduleTask: Task<Void, Never>?
    private var activeTask: Task<Void, Never>?
    private var rollbackCleanupTask: Task<Void, Never>?
    private var lastChannel: UpdateChannel?

    init(
        buildInfo: BuildInfo = BuildInfo(InflectCore.buildInfo()),
        currentStatus: @escaping () -> EngineStatus,
        currentSettings: @escaping () -> UpdateSettings,
        updatesRoot: @escaping () throws -> URL = { URL(filePath: try updatesDir(dataDir: nil), directoryHint: .isDirectory) },
        checkFn: @escaping CheckFn = { try checkForUpdate(channel: $0) },
        downloadFn: @escaping DownloadFn = { try downloadUpdate(update: $0, stagingDir: $1) },
        initialDelay: Duration = UpdateCoordinator.defaultInitialDelay,
        dailyInterval: Duration = UpdateCoordinator.defaultDailyInterval,
        dictationRetryDelay: Duration = UpdateCoordinator.defaultDictationRetryDelay,
        onStateChange: @escaping (UpdateState) -> Void,
        onLog: @escaping (String) -> Void = { NSLog("%@", $0) }
    ) {
        self.buildInfo = buildInfo
        self.currentStatus = currentStatus
        self.currentSettings = currentSettings
        self.updatesRoot = updatesRoot
        self.checkFn = checkFn
        self.downloadFn = downloadFn
        self.initialDelay = initialDelay
        self.dailyInterval = dailyInterval
        self.dictationRetryDelay = dictationRetryDelay
        self.onStateChange = onStateChange
        self.onLog = onLog
        self.lastChannel = currentSettings().channel
    }

    static func isDictationActive(_ status: EngineStatus) -> Bool {
        switch status {
        case .recording, .transcribing, .polishing, .delivering: true
        default: false
        }
    }

    func startScheduling(enabled: Bool) {
        stop()
        guard enabled else { return }

        rollbackCleanupTask = Task { [weak self] in
            try? await Task.sleep(for: Self.defaultRollbackCleanupDelay)
            guard !Task.isCancelled, let self else { return }
            if let root = try? self.updatesRoot() {
                await Task.detached(priority: .background) {
                    MacBundleApplier.cleanupRollbackIfUpdated(updatesRoot: root)
                }.value
            }
        }

        // Development builds never check automatically; manual "Check now" still works.
        guard !buildInfo.isDev, currentSettings().autoCheck else { return }
        scheduleTask = Task { [weak self] in
            guard let self else { return }
            try? await Task.sleep(for: self.initialDelay)
            while !Task.isCancelled {
                await self.runAutomaticCheckOnce()
                try? await Task.sleep(for: self.dailyInterval)
            }
        }
    }

    func stop() {
        scheduleTask?.cancel()
        scheduleTask = nil
        activeTask?.cancel()
        activeTask = nil
        rollbackCleanupTask?.cancel()
        rollbackCleanupTask = nil
    }

    func settingsChanged(_ updated: UpdateSettings, allowAutoSchedule: Bool) {
        if lastChannel != updated.channel {
            lastChannel = updated.channel
            activeTask?.cancel()
            activeTask = nil
            setState(.idle)
        }
        if !allowAutoSchedule || buildInfo.isDev || !updated.autoCheck {
            scheduleTask?.cancel()
            scheduleTask = nil
        } else if scheduleTask == nil {
            startScheduling(enabled: true)
        }
    }

    func checkNow() {
        if Self.isDictationActive(currentStatus()) {
            deferredCheckCount += 1
            onLog("updater: deferred manual update check while dictation is active")
            return
        }
        if case .checking = state { return }
        if case .downloading = state { return }
        if case .applying = state { return }
        activeTask?.cancel()
        activeTask = Task { [weak self] in
            await self?.performCheckAndStage(manual: true)
        }
    }

    /// Runs one automatic check, deferring until dictation is idle if a dictation is active.
    func runAutomaticCheckOnce() async {
        while !Task.isCancelled {
            guard !buildInfo.isDev, currentSettings().autoCheck else { return }
            if Self.isDictationActive(currentStatus()) {
                deferredCheckCount += 1
                onLog("updater: deferred automatic update check while dictation is active")
                try? await Task.sleep(for: dictationRetryDelay)
                continue
            }
            await performCheckAndStage(manual: false)
            return
        }
    }

    @discardableResult
    func performCheckAndStage(manual: Bool) async -> UpdateState {
        if Self.isDictationActive(currentStatus()) {
            deferredCheckCount += 1
            onLog("updater: deferred update check while dictation is active")
            return state
        }
        let channel = currentSettings().channel
        if manual { setState(.checking) }
        checkCallCount += 1
        let checkFn = self.checkFn
        let outcome: Result<FfiUpdateCheckOutcome, Error> = await Task.detached(priority: .utility) {
            Result { try checkFn(channel) }
        }.value
        guard !Task.isCancelled else { return state }

        switch outcome {
        case .failure(let error):
            if manual {
                setState(.failed(message: error.userMessage, releasesUrl: releasesPageUrl()))
            } else {
                onLog("updater: background check failed: \(error.userMessage)")
            }
            return state
        case .success(.upToDate), .success(.noAssetForPlatform):
            setState(.upToDate)
            return state
        case .success(.unsupportedSchema(let schema, let releasesUrl)):
            setState(.unsupportedSchema(schema: schema, releasesUrl: releasesUrl))
            return state
        case .success(.available(let available)):
            if case .ready(let existing) = state, existing.build == available.build, existing.channel == available.channel {
                return state
            }
            if Self.isDictationActive(currentStatus()) {
                deferredCheckCount += 1
                onLog("updater: deferred update download while dictation is active")
                return state
            }
            setState(.downloading(version: available.version))
            let stagingPath: String
            do {
                let root = try updatesRoot()
                stagingPath = root.appending(path: "staging", directoryHint: .isDirectory).path
            } catch {
                setState(.failed(message: error.userMessage, releasesUrl: available.notesUrl))
                return state
            }
            let downloadFn = self.downloadFn
            let downloaded: Result<FfiStagedUpdate, Error> = await Task.detached(priority: .background) {
                Result { try downloadFn(available, stagingPath) }
            }.value
            guard !Task.isCancelled else { return state }
            switch downloaded {
            case .success(let staged):
                setState(.ready(StagedUpdate(staged)))
            case .failure(let error):
                setState(.failed(message: error.userMessage, releasesUrl: available.notesUrl))
            }
            return state
        }
    }

    /// Verifies and applies the staged update. Never interrupts an active dictation.
    /// Returns `true` when the bundle was swapped and the relauncher was started.
    func applyReadyUpdate(
        targetBundle: URL = Bundle.main.bundleURL,
        extraRelaunchArgs: [String] = [],
        terminateAndRelaunch: @escaping (URL, [String]) throws -> Void
    ) async -> Bool {
        guard case .ready(let staged) = state else { return false }
        if Self.isDictationActive(currentStatus()) {
            onLog("updater: deferred apply while dictation is active")
            return false
        }
        setState(.applying(version: staged.version))
        let root: URL
        do {
            root = try updatesRoot()
        } catch {
            setState(.failed(message: error.userMessage, releasesUrl: staged.notesUrl))
            return false
        }

        let unpackResult: Result<URL, Error> = await Task.detached(priority: .userInitiated) {
            Result { try MacBundleApplier.unpackAndVerify(zipPath: staged.assetPath, updatesRoot: root, targetBundle: targetBundle) }
        }.value

        let candidateApp: URL
        switch unpackResult {
        case .success(let url): candidateApp = url
        case .failure(let error):
            setState(.failed(message: error.userMessage, releasesUrl: staged.notesUrl))
            return false
        }

        // Dictation wins if one started while unpacking or verifying the signature.
        if Self.isDictationActive(currentStatus()) {
            try? FileManager.default.removeItem(at: MacBundleApplier.unpackedDirectoryURL(updatesRoot: root))
            onLog("updater: aborted apply because dictation started")
            setState(.ready(staged))
            return false
        }

        do {
            _ = try MacBundleApplier.swapBundles(
                candidateApp: candidateApp,
                targetBundle: targetBundle,
                updatesRoot: root,
                stagedZipPath: staged.assetPath
            )
            try terminateAndRelaunch(targetBundle, extraRelaunchArgs)
            return true
        } catch {
            setState(.failed(message: error.userMessage, releasesUrl: staged.notesUrl))
            return false
        }
    }

    private func setState(_ next: UpdateState) {
        guard state != next else { return }
        state = next
        onStateChange(next)
    }
}
