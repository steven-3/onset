#if os(macOS)
import Foundation
import Testing
import WebKit
@testable import Onset

private let english = Locale(identifier: "en-US")

/// Real speech through Apple's real recognizer, at the speed of speech. Skipped on a Mac that has
/// not downloaded English.
@MainActor
@Suite(.serialized, .enabled("English is not installed") {
    await SpeechCatalog.current().model(for: english)?.isInstalled == true
})
struct RealSpeechTests {
    @Test(arguments: [
        ("Samantha", "Hi Sam, thanks for sending the report yesterday. I read it on the train this morning, and I think the last chapter needs another look."),
        ("Moira", "The new keyboard writes what I say while I am still talking, and it cleans up the text when I stop."),
    ])
    func aDictationWritesWhatWasSaid(_ voice: String, _ said: String) async throws {
        await AppleRecognizer.prepare(language: english)
        let microphone = ClipMicrophone(try await SpokenClip.say(said, voice: voice))
        let cleaner = Cleaner(rewriter: nil) {
            .init(vocabulary: [], smartFormatting: true, language: english)
        }
        let session = DictationSession(.init(
            source: { microphone }, recognizer: { AppleRecognizer() }, language: { english },
            clean: { await cleaner.clean($0, mode: $1) }))
        var firstWord: Duration?
        var updates = 0
        var result: DictationResult?
        session.onWords = { text in
            updates += 1
            if firstWord == nil, !text.isEmpty { firstWord = .now - microphone.began }
        }
        session.onFinish = { result = $0 }

        session.start(mode: "clean")
        while !microphone.isDone { try await Task.sleep(for: .milliseconds(10)) }
        let stopped = ContinuousClock.now
        session.stop()
        while result == nil { try await Task.sleep(for: .milliseconds(1)) }
        let final = ContinuousClock.now - stopped

        let heard = try #require(result).heard
        let errors = wordErrors(heard, against: said)
        print("SPEECH \(voice): first word \(firstWord.map(\.description) ?? "never"), "
            + "final \(final), errors \(errors), \(updates) updates\n  \(result?.text ?? "")")
        #expect(result?.problem == nil)
        #expect(errors <= 0.1, "\(heard)")
        #expect(try #require(firstWord) < .seconds(2.5))
        #expect(final < .seconds(1))
        #expect(wordErrors(try #require(result).text, against: said) <= 0.1)
    }

    /// The model loads while the user already talks. Fast, like sound that waited.
    @Test(arguments: [SpeechModel.Kind.transcriber, .dictation])
    func nothingSaidBeforeTheModelIsReadyIsLost(_ kind: SpeechModel.Kind) async throws {
        let said = "Tell the driver to wait at the back entrance. We will be there soon."
        var catalog = await SpeechCatalog.current()
        if kind == .dictation { catalog.transcriber = .init() }
        guard catalog.model(for: english)?.isInstalled == true else { return }
        let recognizer = AppleRecognizer(catalog: catalog)
        let clip = try await SpokenClip.say(said)
        let words = try await recognizer.start(language: english, hints: ["Onset"])
        let shown = Task {
            var last = HeardWords()
            for try await next in words { last = next }
            return last
        }
        for start in stride(from: 0, to: clip.count, by: 800) {
            await recognizer.feed(Samples(clip[start..<min(start + 800, clip.count)]))
        }
        let heard = try await recognizer.finish()
        #expect(wordErrors(heard, against: said) == 0, "\(heard)")
        #expect(!heard.contains("  ") && !heard.contains(".."))
        _ = try await shown.value
    }

    /// Without `Leveler` the ending is missing.
    @Test(arguments: [
        ("Tessa", "The train was late again, so I walked to the office and", "nobody noticed that I missed the start"),
        ("Daniel", "The new version is much faster, but it still crashes when", "you open a large file on the old laptop"),
    ])
    func aVoiceThatTrailsOffIsWrittenToTheEnd(_ voice: String, _ start: String, _ end: String) async throws {
        // 30 dB quieter.
        let volume: Float = 0.032
        let clip = try await SpokenClip.say(start, voice: voice)
            + SpokenClip.say(end, voice: voice).map { $0 * volume }
        let microphone = ClipMicrophone(clip)
        let session = DictationSession(.init(
            source: { microphone }, recognizer: { AppleRecognizer() }, language: { english },
            clean: { heard, _ in heard }))
        var result: DictationResult?
        session.onFinish = { result = $0 }
        session.start(mode: "raw")
        while !microphone.isDone { try await Task.sleep(for: .milliseconds(10)) }
        session.stop()
        while result == nil { try await Task.sleep(for: .milliseconds(5)) }
        let heard = try #require(result).heard
        // A quiet word may be written wrong. It may not vanish.
        #expect(heard.split(separator: " ").count >= (start + " " + end).split(separator: " ").count - 2, "\(heard)")
        #expect(heard.contains(end.split(separator: " ").last!), "\(heard)")
    }

    /// The microphone opens after this.
    @Test func aPreparedRecognizerStartsAtOnce() async throws {
        await AppleRecognizer.prepare(language: english)
        var quickest = Duration.seconds(9)
        for _ in 0..<5 {
            let recognizer = AppleRecognizer()
            let began = ContinuousClock.now
            _ = try await recognizer.start(language: english, hints: [])
            quickest = min(quickest, .now - began)
            await recognizer.cancel()
        }
        #expect(quickest < .milliseconds(30))
    }

    @Test func stoppingBeforeAWordIsQuickAndEmpty() async throws {
        let recognizer = AppleRecognizer()
        _ = try await recognizer.start(language: english, hints: [])
        let began = ContinuousClock.now
        #expect(try await recognizer.finish() == "")
        #expect(ContinuousClock.now - began < .seconds(2))
    }

    @Test func cancellingWhileTheModelLoadsEndsTheWords() async throws {
        let recognizer = AppleRecognizer()
        let words = try await recognizer.start(language: english, hints: [])
        await recognizer.feed(Samples(repeating: 0.1, count: 800))
        await recognizer.cancel()
        for try await _ in words { Issue.record("a word after cancel") }
    }

    @Test func aLanguageThatIsNotThereIsSaidBeforeTheMicrophoneOpens() async {
        await #expect(throws: ListeningProblem.languageUnavailable) {
            try await AppleRecognizer().start(language: Locale(identifier: "tlh"), hints: [])
        }
    }

    /// The whole way of the keyboard: a voice in the page, its worklet, the messages, the recognizer.
    @Test func speechSurvivesTheWebMicrophone() async throws {
        let said = "Please remind me to water the plants before we leave for the airport."
        let clip = try await SpokenClip.say(said)
        let window = NSWindow(contentRect: .init(x: 0, y: 0, width: 9, height: 9), styleMask: .borderless,
                              backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        let microphone = WebMicrophone()
        window.contentView?.addSubview(microphone.view)
        try await microphone.pretend(clip)
        let session = DictationSession(.init(
            source: { microphone }, recognizer: { AppleRecognizer() }, language: { english },
            clean: { heard, _ in heard }))
        var result: DictationResult?
        session.onFinish = { result = $0 }
        session.start(mode: "raw")
        try await Task.sleep(for: .seconds(Double(clip.count) / 16_000 + 0.6))
        session.stop()
        while result == nil { try await Task.sleep(for: .milliseconds(5)) }
        #expect(wordErrors(try #require(result).heard, against: said) == 0, "\(result?.heard ?? "")")
    }
}

extension WebMicrophone {
    /// Gives the page a microphone that hears `clip`.
    func pretend(_ clip: Samples) async throws {
        let bytes = clip.withUnsafeBytes { Data($0) }.base64EncodedString()
        try await pretend(asking: """
            const sound = new Float32Array(Uint8Array.fromBase64(clip).buffer)
            const buffer = context.createBuffer(1, sound.length, 16000)
            buffer.copyToChannel(sound, 0)
            const voice = context.createBufferSource()
            voice.buffer = buffer
            tone.frequency.value = 0
            volume.gain.value = 1
            voice.connect(volume)
            voice.start()
            """, values: ["clip": bytes])
    }
}
#endif
