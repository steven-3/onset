import Foundation

/// The folder both processes see. A file is replaced in one step, so nobody reads half of one.
nonisolated struct LinkFolder: Sendable {
    enum File: String, Sendable {
        case app = "app.json"
        case appPulse = "app-pulse.json"
        case keyboard = "keyboard.json"
        case keyboardPulse = "keyboard-pulse.json"
        /// Text that could not be copied yet, while the Live Activity offers it.
        case uncopied = "uncopied.json"
        /// With History off: words that iOS cut short by ending the app, until the user has seen them.
        case rescued = "rescued.json"
        /// What `Drafts` keeps while History is off.
        case draft = "draft.json"
        /// How the last dictations in the keyboard began: `StartNotes`.
        case starts = "starts.json"
    }

    let url: URL
    init(url: URL) { self.url = url }

    @MainActor static var shared: LinkFolder { LinkFolder(url: AppGroup.folder.appending(path: "Link")) }

    func read<Value: Decodable>(_ type: Value.Type, from file: File) -> Value? {
        guard let data = try? Data(contentsOf: path(file)) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }

    func write(_ value: some Encodable, to file: File) throws {
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        try JSONEncoder().encode(value).write(
            to: path(file), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    func remove(_ file: File) { try? FileManager.default.removeItem(at: path(file)) }

    private func path(_ file: File) -> URL { url.appending(path: file.rawValue) }
}

/// Seconds since the phone started, the same in every process and untouched by a clock change.
nonisolated enum LinkClock {
    static var now: Double { Double(clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW)) / 1_000_000_000 }

    /// How long ago `moment` was. A moment from before a restart lies in the future, and is long ago.
    static func age(of moment: Double) -> Double {
        let age = now - moment
        return age < -0.1 ? .infinity : max(0, age)
    }
}

/// How patient each side is.
nonisolated struct LinkTiming: Sendable {
    /// Between two beats of the app, and two looks at its levels.
    var beat = 0.1
    /// Between two beats while the app only keeps the microphone ready.
    var restingBeat = 0.4
    /// Without a beat for this long, the app is dead.
    var deadAfter = 1.0
    /// Without a beat for this long, the keyboard that owned a dictation is gone.
    var keyboardGoneAfter = 3.0
    /// How long the app may take to pick up a new dictation. A later start is not wanted any more.
    var answerWithin = 1.0
    /// How long the last words may take after Stop.
    var finishWithin = 12.0
    /// How long words that arrived without a keyboard wait for one.
    var resultFresh = 60.0
}
