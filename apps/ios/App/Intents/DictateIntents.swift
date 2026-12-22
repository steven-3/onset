import AppIntents

/// What the intents do. They run in the app’s process, which fills this in when it starts. The
/// widgets compile the intents only to name them on their buttons.
struct OutsideActions {
    var toggle: () async -> Listener.Toggled
    /// The app is on screen now. Shows the dictation and starts it there.
    var startInApp: () async -> Void
    var stop: () async -> Void
    var cancel: () -> Void

    static var current: OutsideActions?
}

/// Press to talk, press again to stop and copy. For the Action Button, Control Center, the Lock
/// Screen, Back Tap and Siri.
nonisolated struct DictateIntent: AudioRecordingIntent, LiveActivityIntent {
    static let title: LocalizedStringResource = "Dictate"
    static let description = IntentDescription(
        "Starts listening. Run it again to stop and copy the text.", categoryName: "Dictation")
    static var supportedModes: IntentModes { [.background, .foreground(.dynamic)] }

    @MainActor func perform() async throws -> some IntentResult {
        if let actions = OutsideActions.current, await actions.toggle() != .needsApp { return .result() }
        try await continueInForeground(alwaysConfirm: false)
        await OutsideActions.current?.startInApp()
        return .result()
    }
}

/// The Stop button of the Live Activity.
nonisolated struct StopDictationIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Stop and copy"
    static let isDiscoverable = false

    @MainActor func perform() async throws -> some IntentResult {
        await OutsideActions.current?.stop()
        return .result()
    }
}

/// The Cancel button of the Live Activity.
nonisolated struct CancelDictationIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Cancel dictation"
    static let isDiscoverable = false

    @MainActor func perform() async throws -> some IntentResult {
        OutsideActions.current?.cancel()
        return .result()
    }
}
