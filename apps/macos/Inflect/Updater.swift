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

    var ffiRecord: FfiStagedUpdate {
        FfiStagedUpdate(
            channel: channel,
            version: version,
            build: build,
            commit: commit,
            notesUrl: notesUrl,
            assetPath: assetPath,
            size: size,
            sha256: sha256
        )
    }
}

nonisolated enum UpdateFailure: Equatable, Codable, Sendable {
    case check(String), download(String), install(String)
    /// Another identity signed the new version, so this copy must refuse it, now and later.
    case replaceByHand
    /// The new version is in place but did not start by itself.
    case reopen
}

nonisolated enum UpdateState: Equatable, Codable, Sendable {
    case idle
    /// A click on Check for updates waits for the dictation to end.
    case waitingToCheck
    case checking
    case upToDate
    case downloading(version: String)
    case ready(StagedUpdate)
    /// A click on Restart to update waits for the dictation to end.
    case waitingToInstall(version: String)
    case applying(version: String)
    case unsupportedSchema(schema: UInt32, releasesUrl: String)
    case failed(UpdateFailure, releasesUrl: String)
    /// This is the first start of a new version.
    case updated(version: String)

    /// What the popover and Settings both say.
    var line: String {
        switch self {
        case .idle: "Check for new releases on GitHub."
        case .waitingToCheck: updateLine(line: .checkWaits)
        case .checking: updateLine(line: .checking)
        case .upToDate: updateLine(line: .upToDate)
        case .downloading(let version): updateLine(line: .downloading(version: version))
        case .ready(let update): updateLine(line: .ready(version: update.version))
        case .waitingToInstall(let version): updateLine(line: .installWaits(version: version))
        case .applying(let version): updateLine(line: .installing(version: version))
        case .unsupportedSchema: updateLine(line: .newerFormat)
        case .failed(.check(let reason), _): updateLine(line: .checkFailed(reason: reason))
        case .failed(.download(let reason), _): updateLine(line: .downloadFailed(reason: reason))
        case .failed(.install(let reason), _): updateLine(line: .installFailed(reason: reason))
        case .failed(.replaceByHand, _): updateLine(line: .replaceByHand)
        case .failed(.reopen, _): updateLine(line: .reopen)
        case .updated(let version): updateLine(line: .done(version: version))
        }
    }

    /// Onset cannot go on with the update by itself.
    var stuck: Bool {
        switch self {
        case .unsupportedSchema, .failed: true
        default: false
        }
    }

    var busy: Bool {
        switch self {
        case .waitingToCheck, .checking, .downloading, .waitingToInstall, .applying: true
        default: false
        }
    }

    /// The step this state is in the app's log.
    fileprivate var logged: (step: FfiUpdateStep, version: String?, reason: String?)? {
        switch self {
        case .idle: nil
        case .waitingToCheck: (.waiting, nil, nil)
        case .checking: (.checking, nil, nil)
        case .upToDate: (.upToDate, nil, nil)
        case .downloading(let version): (.downloading, version, nil)
        case .ready(let update): (.ready, update.version, nil)
        case .waitingToInstall(let version): (.waiting, version, nil)
        case .applying(let version): (.installing, version, nil)
        case .unsupportedSchema(let schema, _): (.newerFormat, nil, "schema \(schema)")
        case .failed(.check(let reason), _): (.checkFailed, nil, reason)
        case .failed(.download(let reason), _): (.downloadFailed, nil, reason)
        case .failed(.install(let reason), _): (.installFailed, nil, reason)
        case .failed(.replaceByHand, _): (.refused, nil, "the new version is not signed by the same identity as this copy")
        case .failed(.reopen, _): (.installFailed, nil, "installed, but the new version did not start by itself")
        case .updated(let version): (.done, version, nil)
        }
    }
}

nonisolated enum MacUpdateError: LocalizedError {
    case notAnAppBundle(String)
    case bundleDirectoryNotWritable(String)
    case stagedVerificationFailed(String)
    case unpackFailed(String)
    case missingAppInArchive
    case needsNewerSystem(String)
    case invalidCodeSignature(String)
    case untrustedCodeSignature(OSStatus)
    case swapFailed(String)
    case relaunchFailed(String)
    case dictationUnsaved

    var errorDescription: String? {
        switch self {
        case .notAnAppBundle(let path):
            "Onset is not running from an app bundle (\(path)). Download the update from GitHub Releases."
        case .bundleDirectoryNotWritable(let dir):
            "Onset cannot update itself because \(dir) is not writable. Move Onset to a writable folder or download the update from GitHub Releases."
        case .stagedVerificationFailed(let detail):
            "The downloaded update failed integrity verification before unpacking: \(detail)"
        case .unpackFailed(let detail):
            "Could not unpack the downloaded update: \(detail)"
        case .missingAppInArchive:
            "The downloaded update archive does not contain Onset.app."
        case .needsNewerSystem(let version):
            "The update needs macOS \(version) or later."
        case .invalidCodeSignature(let detail):
            "The downloaded update failed code signature verification: \(detail)"
        case .untrustedCodeSignature(let status):
            "The downloaded update is not signed by the same identity as this app (OSStatus \(status))."
        case .swapFailed(let detail):
            "Could not replace Onset.app: \(detail)"
        case .relaunchFailed(let detail):
            detail
        case .dictationUnsaved:
            CoreCopy.updateDictationUnsaved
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

    /// Re-verifies the staged archive's size and SHA-256 against the signed manifest, unpacks it
    /// into `<updatesRoot>/unpacked`, and validates that `Onset.app` passes strict code signing and
    /// satisfies the running app's designated requirement. Refused bundles and zips are deleted.
    static func unpackAndVerify(
        staged: StagedUpdate,
        updatesRoot: URL,
        targetBundle: URL
    ) throws -> URL {
        try ensureBundleParentWritable(targetBundle)
        let fm = FileManager.default
        let unpackedDir = unpackedDirectoryURL(updatesRoot: updatesRoot)
        let zipURL = URL(filePath: staged.assetPath)

        func rejectAndCleanup(_ error: Error) -> Error {
            try? fm.removeItem(at: unpackedDir)
            try? fm.removeItem(at: zipURL)
            return error
        }

        // Re-verify staged archive right before unpacking to catch swaps in the user-writable
        // staging folder between download and apply.
        do {
            try verifyStagedUpdate(staged: staged.ffiRecord)
        } catch {
            throw rejectAndCleanup(MacUpdateError.stagedVerificationFailed(error.userMessage))
        }

        try? fm.removeItem(at: unpackedDir)
        try fm.createDirectory(at: unpackedDir, withIntermediateDirectories: true)

        let ditto = runTool("/usr/bin/ditto", arguments: ["-x", "-k", staged.assetPath, unpackedDir.path])
        guard ditto.status == 0 else {
            throw rejectAndCleanup(MacUpdateError.unpackFailed(ditto.stderr.isEmpty ? "exit \(ditto.status)" : ditto.stderr))
        }

        let candidate = unpackedDir.appending(path: "Onset.app", directoryHint: .isDirectory)
        do {
            try verifyBundle(at: candidate)
        } catch {
            throw rejectAndCleanup(error)
        }

        return candidate
    }

    static func verifyBundle(at candidate: URL) throws {
        guard let values = try? candidate.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey]),
              values.isDirectory == true, values.isSymbolicLink != true
        else {
            throw MacUpdateError.missingAppInArchive
        }
        try checkSystem(for: candidate)

        let verify = runTool("/usr/bin/codesign", arguments: ["--verify", "--deep", "--strict", candidate.path])
        guard verify.status == 0 else {
            throw MacUpdateError.invalidCodeSignature(verify.stderr.isEmpty ? "exit \(verify.status)" : verify.stderr)
        }

        try verifyDesignatedRequirement(candidateApp: candidate)
    }

    /// An app that macOS refuses to start would take the place of one that works, and could not update itself again.
    static func checkSystem(for candidate: URL, running: OperatingSystemVersion = ProcessInfo.processInfo.operatingSystemVersion) throws {
        let info = NSDictionary(contentsOf: candidate.appending(path: "Contents/Info.plist"))
        guard let needed = info?["LSMinimumSystemVersion"] as? String else { return }
        let parts = needed.split(separator: ".").map { Int($0) ?? 0 } + [0, 0, 0]
        guard (running.majorVersion, running.minorVersion, running.patchVersion) >= (parts[0], parts[1], parts[2]) else {
            throw MacUpdateError.needsNewerSystem(needed)
        }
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

    /// Moves `targetBundle` into `<updatesRoot>/rollback/Onset.app`, moves `candidateApp` into
    /// `targetBundle`, and re-verifies `targetBundle` in place with the same strict signature and
    /// designated requirement check. If the move or post-move verification fails, deletes any bad
    /// bundle and restores the rollback copy, reporting the rollback path if restoring also fails.
    static func swapBundles(
        candidateApp: URL,
        targetBundle: URL,
        updatesRoot: URL,
        stagedZipPath: String,
        beforeMoveToTarget: (() -> Void)? = nil,
        verifyInstalledBundle: (URL) throws -> Void = MacBundleApplier.verifyBundle(at:)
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
            throw MacUpdateError.swapFailed(
                "could not move current bundle aside (\(error.localizedDescription)). The previous version was kept."
            )
        }

        beforeMoveToTarget?()

        func restoreRollback(reason: String) -> MacUpdateError {
            do {
                if fm.fileExists(atPath: targetBundle.path) {
                    try fm.removeItem(at: targetBundle)
                }
                try fm.moveItem(at: rollbackApp, to: targetBundle)
                return MacUpdateError.swapFailed("\(reason). The previous version was kept.")
            } catch {
                return MacUpdateError.swapFailed(
                    "\(reason). Restoring the previous version also failed (\(error.localizedDescription)); the rollback copy is at \(rollbackApp.path)."
                )
            }
        }

        do {
            try fm.moveItem(at: candidateApp, to: targetBundle)
        } catch {
            let err = restoreRollback(reason: "could not move new bundle into place (\(error.localizedDescription))")
            try? fm.removeItem(at: unpackedDirectoryURL(updatesRoot: updatesRoot))
            throw err
        }

        do {
            try verifyInstalledBundle(targetBundle)
        } catch {
            try? fm.removeItem(at: targetBundle)
            let err = restoreRollback(reason: "installed bundle failed post-move verification (\(error.localizedDescription))")
            try? fm.removeItem(at: unpackedDirectoryURL(updatesRoot: updatesRoot))
            try? fm.removeItem(atPath: stagedZipPath)
            throw err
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

    /// Whether this is the first start of a version that replaced another one. True once per version.
    static func firstStartAfterUpdate(updatesRoot: URL, runningBundle: URL = Bundle.main.bundleURL) -> Bool {
        let told = updatesRoot.appending(path: "told-version")
        guard let running = bundleVersion(at: runningBundle),
              let previous = bundleVersion(at: rollbackBundleURL(updatesRoot: updatesRoot)), previous != running,
              (try? String(contentsOf: told, encoding: .utf8)) != running else { return false }
        do { try running.write(to: told, atomically: true, encoding: .utf8) } catch { return false }
        return true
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
        showWindow: Bool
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
        exec /usr/bin/open "$@" --args "$ONSET_RELAUNCH_WINDOW"
        """

        let process = Process()
        process.executableURL = URL(filePath: "/bin/sh")
        process.arguments = ["-c", script]
        var env = ProcessInfo.processInfo.environment
        env["ONSET_RELAUNCH_BUNDLE"] = bundleURL.path
        env["ONSET_RELAUNCH_OWNER_PID"] = String(ownerPID)
        env["ONSET_RELAUNCH_PANEL_PID"] = String(panelPID ?? 0)
        env["ONSET_RELAUNCH_WINDOW"] = windowArgument(showWindow)
        process.environment = env
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
    }

    /// Always says which, because a start that says nothing looks like one by the user and opens a window.
    private static func windowArgument(_ show: Bool) -> String { show ? "--show" : "--quiet" }

    /// Fallback launch used if the detached shell relauncher cannot start after swapping bundles.
    static func launchBundleDirectly(bundleURL: URL, showWindow: Bool) throws {
        let env = ProcessInfo.processInfo.environment
        var args = ["-n"]
        for key in ["INFLECT_HOME", "INFLECT_PASTEBOARD", "INFLECT_MODELS_DIR"] {
            if let value = env[key], !value.isEmpty {
                args.append(contentsOf: ["--env", "\(key)=\(value)"])
            }
        }
        args.append(bundleURL.path)
        args += ["--args", windowArgument(showWindow)]

        let process = Process()
        process.executableURL = URL(filePath: "/usr/bin/open")
        process.arguments = args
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

/// Schedules background update checks, downloads verified assets, in the background unless the user
/// asked, and coordinates the Mac apply step while never interrupting an active dictation. A click
/// made during a dictation waits for its end instead of being dropped.
@MainActor final class UpdateCoordinator {
    typealias CheckFn = @Sendable (UpdateChannel) throws -> FfiUpdateCheckOutcome
    typealias DownloadFn = @Sendable (FfiAvailableUpdate, String) throws -> FfiStagedUpdate
    typealias PrepareFn = @Sendable (StagedUpdate, _ updatesRoot: URL, _ targetBundle: URL) throws -> URL
    typealias Log = (FfiUpdateStep, _ version: String?, _ reason: String?) -> Void

    static let defaultInitialDelay: Duration = .seconds(15)
    static let defaultDictationRetryDelay: Duration = .milliseconds(500)
    static let defaultRollbackCleanupDelay: Duration = .seconds(30)
    /// How long an install waits for words that are not in History yet. A model that does not load or
    /// a full disk can keep them out for ever.
    static let defaultUnsavedWait: Duration = .seconds(60)

    private(set) var state: UpdateState = .idle
    private(set) var checkCallCount = 0

    let buildInfo: BuildInfo
    private let currentStatus: () -> EngineStatus
    private let currentSettings: () -> UpdateSettings
    private let updatesRoot: () throws -> URL
    private let checkFn: CheckFn
    private let downloadFn: DownloadFn
    private let prepareFn: PrepareFn
    private let onStateChange: (UpdateState) -> Void
    private let onLog: Log
    private let initialDelay: Duration
    private let checkInterval: (UpdateChannel) -> Duration
    private let retryDelay: (_ failures: UInt32) -> Duration
    private let dictationRetryDelay: Duration
    private let unsavedWait: Duration

    private var scheduleTask: Task<Void, Never>?
    private var lastLook: ContinuousClock.Instant?
    private let lookAgainAfter: Duration
    private var activeTask: Task<UpdateState, Never>?
    /// The last download begun. It runs to its end also when its check was abandoned.
    private var download: Task<Result<FfiStagedUpdate, Error>, Never>?
    private var rollbackCleanupTask: Task<Void, Never>?
    private var lastChannel: UpdateChannel?
    /// Checks in a row that got no answer.
    private var unansweredChecks: UInt32 = 0
    private var checkPromotedToManual = false
    private var checkGeneration: UInt64 = 0
    /// Set once a new version was refused for its signature. No later one can pass.
    private var mustBeReplaced = false

    init(
        buildInfo: BuildInfo = BuildInfo(InflectCore.buildInfo()),
        currentStatus: @escaping () -> EngineStatus,
        currentSettings: @escaping () -> UpdateSettings,
        updatesRoot: @escaping () throws -> URL = { URL(filePath: try updatesDir(dataDir: nil), directoryHint: .isDirectory) },
        checkFn: @escaping CheckFn = { try checkForUpdate(channel: $0) },
        downloadFn: @escaping DownloadFn = { try downloadUpdate(update: $0, stagingDir: $1) },
        prepareFn: @escaping PrepareFn = {
            try MacBundleApplier.unpackAndVerify(staged: $0, updatesRoot: $1, targetBundle: $2)
        },
        initialDelay: Duration = UpdateCoordinator.defaultInitialDelay,
        checkInterval: @escaping (UpdateChannel) -> Duration = { .seconds(updateCheckIntervalSecs(channel: $0)) },
        retryDelay: @escaping (_ failures: UInt32) -> Duration = { .seconds(updateRetryDelaySecs(failures: $0)) },
        dictationRetryDelay: Duration = UpdateCoordinator.defaultDictationRetryDelay,
        unsavedWait: Duration = UpdateCoordinator.defaultUnsavedWait,
        lookAgainAfter: Duration = .seconds(60),
        onStateChange: @escaping (UpdateState) -> Void,
        onLog: @escaping Log
    ) {
        self.buildInfo = buildInfo
        self.currentStatus = currentStatus
        self.currentSettings = currentSettings
        self.updatesRoot = updatesRoot
        self.checkFn = checkFn
        self.downloadFn = downloadFn
        self.prepareFn = prepareFn
        self.initialDelay = initialDelay
        self.checkInterval = checkInterval
        self.retryDelay = retryDelay
        self.dictationRetryDelay = dictationRetryDelay
        self.unsavedWait = unsavedWait
        self.lookAgainAfter = lookAgainAfter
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

    private var dictating: Bool { Self.isDictationActive(currentStatus()) }

    /// Says once that this start is the first one of a new version, and returns that version.
    func noteFirstStartAfterUpdate() -> String? {
        guard let root = try? updatesRoot(), MacBundleApplier.firstStartAfterUpdate(updatesRoot: root) else { return nil }
        enter(.updated(version: buildInfo.version))
        return buildInfo.version
    }

    func startScheduling(enabled: Bool) {
        stopScheduling()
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
                let failures = self.unansweredChecks
                let wait = failures == 0 ? self.checkInterval(self.currentSettings().channel) : self.retryDelay(failures)
                // The tolerance lets macOS join this with other work instead of waking the Mac for it.
                try? await Task.sleep(for: wait, tolerance: wait / 10)
            }
        }
    }

    private func stopScheduling() {
        scheduleTask?.cancel()
        scheduleTask = nil
        rollbackCleanupTask?.cancel()
        rollbackCleanupTask = nil
    }

    private func abandonCheck() {
        checkGeneration &+= 1
        activeTask?.cancel()
        activeTask = nil
        checkPromotedToManual = false
    }

    func stop() {
        stopScheduling()
        abandonCheck()
    }

    func settingsChanged(_ updated: UpdateSettings, allowAutoSchedule: Bool) {
        if lastChannel != updated.channel {
            lastChannel = updated.channel
            // An install under way has passed the point where the channel matters.
            if case .applying = state {} else {
                abandonCheck()
                enter(.idle)
            }
            // The new channel does not wait for the next check of the old one.
            scheduleTask?.cancel()
            scheduleTask = nil
        }
        if !allowAutoSchedule || buildInfo.isDev || !updated.autoCheck {
            scheduleTask?.cancel()
            scheduleTask = nil
        } else if scheduleTask == nil {
            startScheduling(enabled: true)
        }
    }

    func checkNow() {
        _ = startCheckTask(manual: true)
    }

    /// Runs one automatic check, deferring until dictation is idle if a dictation is active.
    func runAutomaticCheckOnce() async {
        guard !buildInfo.isDev, currentSettings().autoCheck else { return }
        if let task = startCheckTask(manual: false) { _ = await task.value }
    }

    /// Looks for an update now, because the menu opened or the Mac woke up: moments at which the
    /// schedule may be behind and somebody looks. Not when the last look was a moment ago.
    func lookNow() {
        guard scheduleTask != nil else { return }
        if let lastLook, ContinuousClock.now - lastLook < lookAgainAfter { return }
        Task { await runAutomaticCheckOnce() }
    }

    @discardableResult
    func performCheckAndStage(manual: Bool) async -> UpdateState {
        if let task = startCheckTask(manual: manual) ?? activeTask { return await task.value }
        return state
    }

    /// Reserves the single in-flight check/download slot synchronously so a manual "Check now"
    /// during an automatic check never starts a second overlapping download.
    private func startCheckTask(manual: Bool) -> Task<UpdateState, Never>? {
        switch state {
        case .waitingToInstall, .applying: return nil
        default: break
        }
        if manual {
            checkPromotedToManual = true
            // A download that is ready stays ready while a newer one is looked for.
            switch state {
            case .ready, .downloading: break
            default: enter(dictating ? .waitingToCheck : .checking)
            }
        }
        guard activeTask == nil else { return nil }
        let generation = checkGeneration
        let task = Task<UpdateState, Never> { [weak self] in
            guard let self else { return .idle }
            return await self.runReservedCheck(generation: generation)
        }
        activeTask = task
        return task
    }

    /// False when the wait was called off.
    private func dictationEnded(_ generation: UInt64) async -> Bool {
        while dictating {
            try? await Task.sleep(for: dictationRetryDelay)
            guard !Task.isCancelled, checkGeneration == generation else { return false }
        }
        return checkGeneration == generation
    }

    private func runReservedCheck(generation: UInt64) async -> UpdateState {
        defer {
            if checkGeneration == generation {
                checkPromotedToManual = false
                activeTask = nil
            }
        }

        guard await dictationEnded(generation) else { return state }
        if !checkPromotedToManual { onLog(.checking, nil, nil) }
        else if state == .waitingToCheck { enter(.checking) }
        let channel = currentSettings().channel
        checkCallCount += 1
        lastLook = .now
        let checkFn = self.checkFn
        let outcome: Result<FfiUpdateCheckOutcome, Error> = await Task.detached(priority: .utility) {
            Result { try checkFn(channel) }
        }.value
        guard !Task.isCancelled, checkGeneration == generation else { return state }
        if case .success = outcome { unansweredChecks = 0 }

        switch outcome {
        case .failure(let error):
            unansweredChecks += 1
            if case .ready = state {
                onLog(.checkFailed, nil, error.userMessage)
            } else if checkPromotedToManual {
                enter(.failed(.check(error.userMessage), releasesUrl: releasesPageUrl()))
            } else {
                onLog(.checkFailed, nil, error.userMessage)
            }
            return state
        case .success(.upToDate), .success(.noAssetForPlatform):
            enter(.upToDate)
            return state
        case .success(.unsupportedSchema(let schema, let releasesUrl)):
            enter(.unsupportedSchema(schema: schema, releasesUrl: releasesUrl))
            return state
        case .success(.available(let available)):
            if case .ready(let existing) = state, existing.build == available.build, existing.channel == available.channel {
                enter(state)
                return state
            }
            if mustBeReplaced {
                enter(.failed(.replaceByHand, releasesUrl: releasesPageUrl()))
                return state
            }
            if dictating {
                if checkPromotedToManual { enter(.waitingToCheck) }
                guard await dictationEnded(generation) else { return state }
            }
            enter(.downloading(version: available.version))
            let stagingPath: String
            do {
                let root = try updatesRoot()
                stagingPath = root.appending(path: "staging", directoryHint: .isDirectory).path
            } catch {
                enter(.failed(.download(error.userMessage), releasesUrl: available.notesUrl))
                return state
            }
            // Downloads share a folder, and each one clears it of all other files when it ends.
            if let earlier = download {
                _ = await earlier.value
                guard !Task.isCancelled, checkGeneration == generation else { return state }
            }
            let downloadFn = self.downloadFn
            // A busy Mac can hold back a background task for many seconds, and here somebody waits for it.
            let download = Task.detached(priority: checkPromotedToManual ? .userInitiated : .background) {
                Result { try downloadFn(available, stagingPath) }
            }
            self.download = download
            let downloaded = await download.value
            guard !Task.isCancelled, checkGeneration == generation else { return state }
            switch downloaded {
            case .success(let staged):
                enter(.ready(StagedUpdate(staged)))
            case .failure(let error):
                enter(.failed(.download(error.userMessage), releasesUrl: available.notesUrl))
            }
            return state
        }
    }

    /// Verifies and applies the staged update. Never interrupts an active dictation: it waits for
    /// the end of one. The bundle is swapped only after `stopIfNothingWaits` agreed, and from then on
    /// no dictation can start. Returns `true` when the bundle was swapped and the relauncher was
    /// started. After `false` the shortcut may be off.
    func applyReadyUpdate(
        targetBundle: URL = Bundle.main.bundleURL,
        beforeMoveToTarget: (@Sendable () -> Void)? = nil,
        stopIfNothingWaits: () async throws -> Bool,
        terminateAndRelaunch: @escaping (URL) throws -> Void
    ) async -> Bool {
        guard case .ready(let staged) = state else { return false }
        func fail(_ error: Error) -> Bool {
            if case MacUpdateError.untrustedCodeSignature = error {
                mustBeReplaced = true
                enter(.failed(.replaceByHand, releasesUrl: releasesPageUrl()))
            } else {
                enter(.failed(.install(error.userMessage), releasesUrl: staged.notesUrl))
            }
            return false
        }

        // A check still looking for a newer version must not change the state under the install.
        abandonCheck()
        let generation = checkGeneration
        let candidateApp: URL
        let root: URL
        do {
            root = try updatesRoot()
            if dictating {
                enter(.waitingToInstall(version: staged.version))
                guard await dictationEnded(generation) else { return false }
            }
            enter(.applying(version: staged.version))
            let prepareFn = self.prepareFn
            candidateApp = try await Task.detached(priority: .userInitiated) {
                try prepareFn(staged, root, targetBundle)
            }.value
            var stopped = false
            defer { if !stopped { try? FileManager.default.removeItem(at: MacBundleApplier.unpackedDirectoryURL(updatesRoot: root)) } }
            // The engine knows of words this process does not: a cancelled dictation on its way to History.
            var giveUpAt = ContinuousClock.now + unsavedWait
            while true {
                let nothingWaits = try await stopIfNothingWaits()
                guard checkGeneration == generation else { return false }
                if nothingWaits { break }
                enter(.waitingToInstall(version: staged.version))
                if dictating { giveUpAt = .now + unsavedWait }
                guard ContinuousClock.now < giveUpAt else { throw MacUpdateError.dictationUnsaved }
                try? await Task.sleep(for: dictationRetryDelay)
            }
            stopped = true
            enter(.applying(version: staged.version))
        } catch {
            return fail(error)
        }

        let swapResult: Result<URL, Error> = await Task.detached(priority: .userInitiated) {
            Result {
                try MacBundleApplier.swapBundles(
                    candidateApp: candidateApp,
                    targetBundle: targetBundle,
                    updatesRoot: root,
                    stagedZipPath: staged.assetPath,
                    beforeMoveToTarget: beforeMoveToTarget
                )
            }
        }.value
        if case .failure(let error) = swapResult { return fail(error) }

        onLog(.installed, staged.version, nil)
        do {
            try terminateAndRelaunch(targetBundle)
            return true
        } catch {
            enter(.failed(.reopen, releasesUrl: staged.notesUrl))
            return false
        }
    }

    /// Every step is one line in the app's log, also one that changes nothing on screen.
    private func enter(_ next: UpdateState) {
        if let (step, version, reason) = next.logged { onLog(step, version, reason) }
        guard state != next else { return }
        state = next
        onStateChange(next)
    }
}

extension UpdateCoordinator {
    /// The demo's updates: no network and no files. `outcome` is what `--update` names.
    static func demo(_ outcome: String, status: @escaping () -> EngineStatus, settings: @escaping () -> UpdateSettings,
                     onStateChange: @escaping (UpdateState) -> Void, onLog: @escaping Log) -> UpdateCoordinator {
        let version = "0.2.0"
        return UpdateCoordinator(
            currentStatus: status, currentSettings: settings,
            updatesRoot: { FileManager.default.temporaryDirectory.appending(path: "onset-demo-updates") },
            checkFn: { channel in
                Thread.sleep(forTimeInterval: 1.5)
                if outcome == "offline" { throw EngineFailure(message: "GitHub did not answer.") }
                if outcome == "current" { return .upToDate }
                return .available(update: FfiAvailableUpdate(
                    channel: channel, version: version, build: 1, commit: "", published: "", notesUrl: releasesPageUrl(),
                    assetUrl: "", assetSize: 0, assetSha256: "", assetFilename: ""))
            },
            downloadFn: { update, _ in
                Thread.sleep(forTimeInterval: 1.5)
                if outcome == "interrupted" { throw EngineFailure(message: "The connection was lost.") }
                return FfiStagedUpdate(channel: update.channel, version: update.version, build: update.build, commit: "",
                                       notesUrl: update.notesUrl, assetPath: "", size: 0, sha256: "")
            },
            prepareFn: { _, _, target in
                Thread.sleep(forTimeInterval: 1.5)
                if outcome == "refused" { throw MacUpdateError.untrustedCodeSignature(errSecCSReqFailed) }
                throw MacUpdateError.bundleDirectoryNotWritable(target.deletingLastPathComponent().path)
            },
            onStateChange: onStateChange, onLog: onLog
        )
    }
}
