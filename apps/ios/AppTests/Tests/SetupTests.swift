import Foundation
import Testing
@testable import Onset

struct SetupTests {
    let scratch = Scratch()
    let phone = Phone()

    final class Phone {
        var microphone = MicrophoneAccess.notAsked
        var answer = MicrophoneAccess.allowed
    }

    private func setup(only: SetupStep? = nil) -> SetupProgress {
        let phone = phone
        return SetupProgress(settings: scratch.settings, only: only, microphone: .init(
            access: { phone.microphone }, ask: { phone.microphone = phone.answer }))
    }

    /// What the keyboard does when it runs with Full Access.
    private func keyboardRuns() { scratch.store.set(Date(), forKey: "keyboard_seen_with_full_access") }

    @Test func allowingTheMicrophoneGoesOn() async {
        let setup = setup()
        setup.next()
        await setup.askForMicrophone()
        #expect(setup.step == .speech)
    }

    @Test func refusingItStaysUntilSettingsChange() async {
        phone.answer = .refused
        let setup = setup()
        setup.next()
        await setup.askForMicrophone()
        #expect(setup.step == .microphone && setup.microphone == .refused)
        phone.microphone = .allowed
        setup.refresh()
        #expect(setup.step == .speech)
    }

    @Test func setupGoesOnWhereIOSEndedTheApp() {
        let before = setup()
        before.next()
        before.next()
        #expect(setup().step == .speech)
    }

    @Test func theKeyboardStepCompletesItselfOnceTheKeyboardRan() {
        let setup = setup()
        while setup.step != .keyboard { setup.next() }
        setup.leaveForSettings()
        setup.refresh()
        #expect(setup.step == .keyboard && setup.visitedSettings)
        keyboardRuns()
        setup.refresh()
        #expect(setup.step == .practice)
    }

    @Test func lookingBackAtAFinishedKeyboardStepDoesNotSkipIt() {
        keyboardRuns()
        let setup = setup()
        while setup.step != .keyboard { setup.next() }
        setup.refresh()
        #expect(setup.step == .keyboard && setup.isKeyboardOn)
    }

    @Test func oneStepOpenedFromSettingsLeavesSetupAlone() {
        scratch.settings.finishedSetup = true
        let speech = setup(only: .speech)
        speech.next()
        #expect(speech.isDone)
        let keyboard = setup(only: .keyboard)
        keyboard.next()
        #expect(keyboard.isDone && keyboard.step == .keyboard && scratch.settings.setupStep == 0)
    }

    @Test func theKeyboardTurnedOnFromSettingsIsTriedAtOnce() {
        let keyboard = setup(only: .keyboard)
        keyboardRuns()
        keyboard.refresh()
        #expect(keyboard.step == .practice && !keyboard.isDone)
        keyboard.next()
        #expect(keyboard.isDone)
    }

    @Test func aKeyboardThatWasTurnedOffIsNotOn() {
        keyboardRuns()
        var keyboards: [String]? = ["en_US@sw=QWERTY;hw=Automatic", "com.example.other"]
        let settings = AppSettings(scratch.store, keyboards: { keyboards })
        #expect(!settings.isKeyboardOn)
        keyboards?.append(AppSettings.keyboardID)
        #expect(settings.isKeyboardOn)
        // iOS did not say.
        keyboards = nil
        #expect(settings.isKeyboardOn)
    }

    @Test func whatIsTriedCountsAfterSetupToo() {
        scratch.settings.finishedSetup = true
        // The keyboard, in its own process.
        Preferences(scratch.store).note(.hold)
        Preferences(scratch.store).note(.undo)
        scratch.settings.refresh()
        #expect(scratch.settings.practiced == [.hold, .undo])
        scratch.settings.forgetPractice()
        Preferences(scratch.store).note(.hold)
        scratch.settings.refresh()
        #expect(scratch.settings.practiced == [.hold])
    }
}

struct SpeechLanguageTests {
    let scratch = Scratch()
    private static let supported = ["en-GB", "en-US", "de-DE", "pt-BR", "zh-CN", "zh-TW"].map(Locale.init)

    private func language(installed: Bool = false, preferred: [String] = [], install: @escaping (Locale, @escaping (Double) -> Void) async throws -> Void = { _, _ in }) -> SpeechLanguage {
        SpeechLanguage(.init(
            supported: { Self.supported }, isInstalled: { _ in installed }, install: install,
            preferred: { preferred.map(Locale.init(identifier:)) }),
            settings: scratch.settings)
    }

    @Test(arguments: [
        ("en-GB", "en-GB"), ("en-DE", "en-US"), ("de-LU", "de-DE"), ("pt-PT", "pt-BR"), ("zh-Hant-TW", "zh-TW"), ("tlh", nil),
    ] as [(String, String?)])
    func thePhonesLanguageFindsTheNearestOneAppleKnows(_ phone: String, _ found: String?) {
        #expect(SpeechLanguage.match(Locale(identifier: phone), in: Self.supported)?.identifier(.bcp47) == found)
    }

    /// Nobody chose a language yet. The phone's first one that Apple's recognizer knows counts.
    @Test(arguments: [(["de-LU", "en-US"], "de-DE"), (["tlh", "pt-PT"], "pt-BR")])
    func aNewPhoneStartsInItsOwnLanguage(_ preferred: [String], _ found: String) async {
        let speech = language(preferred: preferred)
        await speech.check()
        #expect(speech.state == .missing && speech.chosen.identifier(.bcp47) == found)
    }

    @Test func theDownloadReportsAndEnds() async {
        scratch.settings.language = Locale(identifier: "en-US")
        let gate = AsyncStream<Void>.makeStream()
        let speech = language { _, progress in
            progress(0.42)
            for await _ in gate.stream { break }
        }
        await speech.check()
        #expect(speech.state == .missing)
        speech.startDownload()
        #expect(await until { speech.state == .downloading(0.42) })
        gate.continuation.yield()
        #expect(await until { speech.state == .ready })
    }

    @Test func aFailedDownloadCanBeTriedAgain() async {
        var tries = 0
        let speech = language { _, _ in
            tries += 1
            if tries == 1 { throw ListeningProblem.speechUnavailable }
        }
        speech.startDownload()
        #expect(await until { speech.state == .failed })
        speech.startDownload()
        #expect(await until { speech.state == .ready })
    }

    @Test func aLanguageAppleDoesNotKnowIsSaid() async {
        scratch.settings.language = Locale(identifier: "tlh")
        let speech = language()
        await speech.check()
        #expect(speech.state == .unsupported)
        await speech.choose(Locale(identifier: "de-DE"))
        #expect(speech.state == .missing && scratch.settings.language.identifier(.bcp47) == "de-DE")
    }
}

struct AppSettingsTests {
    let scratch = Scratch()

    @Test func theKeyboardReadsWhatTheAppWrote() {
        scratch.settings.mode = "prompt"
        scratch.settings.saveHistory = false
        #expect(Preferences(scratch.store).mode == "prompt" && !Preferences(scratch.store).saveHistory)
    }

    @Test func anotherReadyTimeCountsAtOnce() {
        var heard: [Int] = []
        let (settings, preferences) = (scratch.settings, Preferences(scratch.store))
        settings.onReadyTimeChange = { heard.append(preferences.readyMinutes) }
        settings.readyMinutes = 60
        settings.readyMinutes = 0
        #expect(heard == [60, 0])
    }

    @Test func dictationsAreKeptForeverUntilAskedOtherwise() {
        #expect(scratch.settings.keepDays == nil)
        scratch.settings.keepDays = 30
        #expect(AppSettings(scratch.store).keepDays == 30)
        scratch.settings.keepDays = nil
        #expect(AppSettings(scratch.store).keepDays == nil)
    }

    /// It keeps what the user sounds like, so it is off until asked for, and nothing stays behind.
    @Test func turningOffOnlyMyVoiceForgetsTheVoice() {
        let prints = Voiceprints(file: FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).json"))
        let settings = AppSettings(scratch.store, voiceprints: prints)
        #expect(!settings.ownVoice)
        settings.ownVoice = true
        prints.add([1])
        #expect(AppSettings(scratch.store, voiceprints: prints).ownVoice && prints.load().count == 1)
        settings.ownVoice = false
        #expect(prints.load().isEmpty)
        // A keyboard was in the middle of learning.
        prints.add([1])
        _ = AppSettings(scratch.store, voiceprints: prints)
        #expect(prints.load().isEmpty)
    }
}
