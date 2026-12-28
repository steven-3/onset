import AppKit
import CoreAudio
import AudioToolbox
import InflectCore
import IOKit.ps

/// How the Mac is, and its simple switches. Checks and the demo have a made-up one, and touch neither the volume nor the
/// music of this Mac.
protocol MacSource: AnyObject {
    /// What was asked for and is there.
    func state(_ part: FfiMacPart) async -> FfiMacState
    /// How the volume was, and how it is now. Nil where it cannot be changed.
    func turn(_ turn: FfiTurn) async -> (before: FfiVolume?, now: FfiVolume?)
    func play(_ play: FfiPlay) async -> FfiPlayed
}

/// All of it is public API and needs no permission, but for the music, see `MusicApps`.
final class ThisMac: MacSource {
    private let music = MusicApps()

    func state(_ part: FfiMacPart) async -> FfiMacState {
        FfiMacState(battery: part == .battery || part == .all ? Self.battery() : nil,
                    storage: part == .storage || part == .all ? Self.storage() : nil,
                    volume: part == .volume || part == .all ? SoundOutput.current()?.volume : nil)
    }

    func turn(_ turn: FfiTurn) async -> (before: FfiVolume?, now: FfiVolume?) {
        guard let output = SoundOutput.current(), output.canChange, let before = output.volume else { return (nil, nil) }
        output.set(Self.wanted(turn, from: before), from: before)
        return (before, output.volume)
    }

    func play(_ play: FfiPlay) async -> FfiPlayed { await music.play(play) }

    nonisolated static func wanted(_ turn: FfiTurn, from now: FfiVolume) -> FfiVolume {
        FfiVolume(percent: turn.to ?? UInt64(min(100, max(0, Int64(now.percent) + turn.by))), isMuted: turn.isMuted ?? now.isMuted)
    }

    /// Nil on a Mac without one. That of a mouse or a power supply is not meant.
    private static func battery() -> FfiBattery? {
        guard let info = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
              let sources = IOPSCopyPowerSourcesList(info)?.takeRetainedValue() as? [CFTypeRef] else { return nil }
        return sources.lazy.compactMap { battery(IOPSGetPowerSourceDescription(info, $0)?.takeUnretainedValue() as? [String: Any] ?? [:]) }.first
    }

    nonisolated static func battery(_ source: [String: Any]) -> FfiBattery? {
        guard source[kIOPSTypeKey] as? String == kIOPSInternalBatteryType, source[kIOPSIsPresentKey] as? Bool != false,
              let now = source[kIOPSCurrentCapacityKey] as? Int, let most = source[kIOPSMaxCapacityKey] as? Int, most > 0 else { return nil }
        let charging = source[kIOPSIsChargingKey] as? Bool == true
        // Below 0 while macOS works it out.
        let minutes = source[charging ? kIOPSTimeToFullChargeKey : kIOPSTimeToEmptyKey] as? Int
        return FfiBattery(percent: UInt64(min(100, max(0, (Double(now) / Double(most) * 100).rounded()))),
                          isPluggedIn: source[kIOPSPowerSourceStateKey] as? String == kIOPSACPowerValue, isCharging: charging,
                          minutes: minutes.flatMap { $0 > 0 ? UInt64($0) : nil })
    }

    /// As the Finder counts what is free: with what macOS would clear for something important.
    private static func storage() -> FfiStorage? {
        let keys: Set<URLResourceKey> = [.volumeAvailableCapacityForImportantUsageKey, .volumeTotalCapacityKey]
        guard let values = try? URL(filePath: NSHomeDirectory()).resourceValues(forKeys: keys),
              let free = values.volumeAvailableCapacityForImportantUsage, let all = values.volumeTotalCapacity, all > 0 else { return nil }
        return FfiStorage(free: UInt64(max(0, free)), all: UInt64(all))
    }
}

/// Where the sound goes now.
private struct SoundOutput {
    private let device: AudioObjectID

    static func current() -> SoundOutput? {
        var device = AudioObjectID(kAudioObjectUnknown), size = UInt32(MemoryLayout<AudioObjectID>.size)
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultOutputDevice, mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device) == noErr,
              device != kAudioObjectUnknown else { return nil }
        return SoundOutput(device: device)
    }

    /// The one that the volume keys change, for all channels together.
    private static let level = AudioObjectPropertyAddress(mSelector: kAudioHardwareServiceDeviceProperty_VirtualMainVolume,
                                                          mScope: kAudioDevicePropertyScopeOutput, mElement: kAudioObjectPropertyElementMain)
    private static let mute = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyMute, mScope: kAudioDevicePropertyScopeOutput,
                                                         mElement: kAudioObjectPropertyElementMain)

    private func read<Value: BitwiseCopyable>(_ address: AudioObjectPropertyAddress, _ value: Value) -> Value? {
        var address = address, value = value, size = UInt32(MemoryLayout<Value>.size)
        return AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value) == noErr ? value : nil
    }

    private func write<Value: BitwiseCopyable>(_ address: AudioObjectPropertyAddress, _ value: Value) {
        var address = address, value = value
        AudioObjectSetPropertyData(device, &address, 0, nil, UInt32(MemoryLayout<Value>.size), &value)
    }

    private func canWrite(_ address: AudioObjectPropertyAddress) -> Bool {
        var address = address, can = DarwinBoolean(false)
        return AudioObjectIsPropertySettable(device, &address, &can) == noErr && can.boolValue
    }

    var canChange: Bool { canWrite(Self.level) }

    /// Nil for a display and whatever else has a volume of its own.
    var volume: FfiVolume? {
        guard let level = read(Self.level, Float32(0)) else { return nil }
        return FfiVolume(percent: UInt64((min(1, max(0, level)) * 100).rounded()), isMuted: read(Self.mute, UInt32(0)) == 1)
    }

    func set(_ wanted: FfiVolume, from before: FfiVolume) {
        let canMute = canWrite(Self.mute)
        let percent = wanted.isMuted && !canMute ? 0 : wanted.percent
        if percent != before.percent { write(Self.level, Float32(percent) / 100) }
        if canMute, wanted.isMuted != before.isMuted { write(Self.mute, UInt32(wanted.isMuted ? 1 : 0)) }
    }
}

/// Plays, pauses and skips in Music and Spotify, by the scripts that both offer. The media keys would reach more apps, but
/// they only switch between play and pause, and no public API tells what plays: "pause" could start something. A script says
/// what it means and tells what came of it. macOS asks the user the first time, for each of the two (docs/HELPER.md).
final class MusicApps {
    struct App { let id: String, name: String }
    enum Answer: Equatable { case said(String), refused, failed }

    nonisolated static let all = [App(id: "com.apple.Music", name: "Music"), App(id: "com.spotify.client", name: "Spotify")]

    /// A check has made-up ones.
    var isRunning: (App) -> Bool = { !NSRunningApplication.runningApplications(withBundleIdentifier: $0.id).isEmpty }
    var run: (String) async -> Answer = MusicApps.script

    private struct State { let app: App, playing: Bool, paused: Bool, title: String, by: String }

    func play(_ play: FfiPlay) async -> FfiPlayed {
        // A script would start an app that does not run.
        let apps = Self.all.filter(isRunning)
        var states: [State] = [], trouble: FfiPlayed?
        for app in apps {
            switch await run(Self.source(app, nil)) {
            case .said(let words): states.append(Self.state(app, words))
            case .refused: trouble = trouble ?? .refused(app: app.name)
            case .failed: trouble = trouble ?? .failed(app: app.name)
            }
        }
        let playing = states.first(where: \.playing)
        if play == .play, let playing { return .done(play: .play, title: playing.title, by: playing.by) }
        guard let one = playing ?? (play == .play ? states.first(where: \.paused) ?? states.first : nil) else {
            return trouble ?? (apps.isEmpty ? .notOpen : .silent)
        }
        switch await run(Self.source(one.app, play)) {
        case .said(let words):
            let now = Self.state(one.app, words)
            // Nothing is in the queue, or the app shows a question.
            guard now.playing == (play != .pause) else { return .failed(app: one.app.name) }
            return .done(play: play, title: now.title, by: now.by)
        case .refused: return .refused(app: one.app.name)
        case .failed: return .failed(app: one.app.name)
        }
    }

    private static func state(_ app: App, _ words: String) -> State {
        let lines = words.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        return State(app: app, playing: lines[0] == "playing", paused: lines[0] == "paused", title: lines.count > 1 ? lines[1] : "", by: lines.count > 2 ? lines[2] : "")
    }

    /// Nothing that the user said is in it.
    nonisolated static func source(_ app: App, _ play: FfiPlay?) -> String {
        let order = switch play {
        case nil: ""
        case .play: "play\ndelay 0.5"
        case .pause: "pause\ndelay 0.3"
        case .next: "next track\ndelay 0.7"
        case .previous: "previous track\ndelay 0.7"
        }
        return """
        with timeout of 60 seconds
        tell application id "\(app.id)"
        \(order)
        set how to "stopped"
        if player state is playing then set how to "playing"
        if player state is paused then set how to "paused"
        set what to ""
        set who to ""
        try
        set what to name of current track
        set who to artist of current track
        end try
        return how & linefeed & what & linefeed & who
        end tell
        end timeout
        """
    }

    /// In a program of its own, so that nothing here waits for the app or for the question of macOS.
    @concurrent private nonisolated static func script(_ source: String) async -> Answer {
        let tool = Process(), (said, wrong) = (Pipe(), Pipe())
        tool.executableURL = URL(filePath: "/usr/bin/osascript")
        tool.arguments = ["-e", source]
        (tool.standardOutput, tool.standardError) = (said, wrong)
        let status = await withCheckedContinuation { (done: CheckedContinuation<Int32?, Never>) in
            tool.terminationHandler = { done.resume(returning: $0.terminationStatus) }
            do { try tool.run() } catch {
                tool.terminationHandler = nil
                done.resume(returning: nil)
            }
        }
        guard let status else { return .failed }
        func words(_ pipe: Pipe) -> String { String(decoding: (try? pipe.fileHandleForReading.readToEnd()) ?? Data(), as: UTF8.self) }
        if status == 0 { return .said(words(said).trimmingCharacters(in: .newlines)) }
        // errAEEventNotPermitted
        return words(wrong).contains("-1743") ? .refused : .failed
    }
}
