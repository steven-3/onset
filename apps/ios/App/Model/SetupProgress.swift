import AVFAudio
import Foundation
import Observation

enum SetupStep: Int, CaseIterable {
    case welcome, microphone, speech, keyboard, practice
}

enum MicrophoneAccess: Equatable {
    case notAsked, allowed, refused

    static func current() -> MicrophoneAccess {
        switch AVAudioApplication.shared.recordPermission {
        case .granted: .allowed
        case .denied: .refused
        default: .notAsked
        }
    }
}

/// Which setup step is on screen, and what is known about each.
@Observable
final class SetupProgress {
    struct Microphone {
        var access: () -> MicrophoneAccess = { MicrophoneAccess.current() }
        var ask: () async -> Void = { _ = await AVAudioApplication.requestRecordPermission() }
    }

    private(set) var step: SetupStep
    /// False while the screens move back.
    private(set) var isForward = true
    private(set) var microphone: MicrophoneAccess
    /// The user was sent to Settings from the keyboard step. iOS says nothing about what happened
    /// there until the keyboard runs, so the user may go on.
    private(set) var visitedSettings = false
    private(set) var isDone = false

    @ObservationIgnored private let settings: AppSettings
    @ObservationIgnored private let access: Microphone
    /// One step opened from Settings, not the whole of setup.
    let isSingle: Bool
    @ObservationIgnored private var wasKeyboardOn: Bool

    /// With `only`, that one step is shown and setup ends after it.
    init(settings: AppSettings, only: SetupStep? = nil, microphone access: Microphone = Microphone()) {
        (self.settings, self.access, isSingle) = (settings, access, only != nil)
        step = only ?? SetupStep(rawValue: settings.setupStep) ?? .welcome
        microphone = access.access()
        wasKeyboardOn = settings.keyboardSeen != nil
    }

    var canGoBack: Bool { isSingle || step != .welcome }
    var isKeyboardOn: Bool { settings.keyboardSeen != nil }

    func next() {
        guard !isSingle || step == .keyboard, let next = SetupStep(rawValue: step.rawValue + 1) else {
            return finish()
        }
        go(to: next, forward: true)
    }

    func back() {
        guard !isSingle, let previous = SetupStep(rawValue: step.rawValue - 1) else { return finish() }
        go(to: previous, forward: false)
    }

    func askForMicrophone() async {
        await access.ask()
        microphone = access.access()
        if microphone == .allowed, step == .microphone { next() }
    }

    func leaveForSettings() { visitedSettings = true }

    /// The app is in front again, or a second passed on a step that waits for the keyboard.
    func refresh() {
        let (hadMicrophone, hadKeyboard) = (microphone, wasKeyboardOn)
        microphone = access.access()
        settings.refresh()
        wasKeyboardOn = isKeyboardOn
        if step == .microphone, hadMicrophone == .refused, microphone == .allowed { next() }
        if step == .keyboard, !hadKeyboard, isKeyboardOn { next() }
    }

    private func go(to next: SetupStep, forward: Bool) {
        isForward = forward
        step = next
        if !isSingle { settings.setupStep = next.rawValue }
    }

    /// Ends setup here. Without the keyboard there is nothing to try on the last step.
    func finish() {
        if !isSingle { (settings.finishedSetup, settings.setupStep) = (true, 0) }
        isDone = true
    }
}
