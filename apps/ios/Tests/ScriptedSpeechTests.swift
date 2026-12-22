import Foundation
import Testing
@testable import Onset

@MainActor
struct ScriptedSpeechTests {
    @Test func aScriptPlaysThroughADictation() async throws {
        let script = SpeechScript(text: "Hi Sam. See you at the station", wordsPerSecond: 40)
        let session = DictationSession(.init(
            source: { ScriptedMicrophone() }, recognizer: { ScriptedRecognizer(script) },
            clean: { heard, _ in heard }))
        var shown: [String] = []
        var result: DictationResult?
        session.onWords = { shown.append($0) }
        session.onFinish = { result = $0 }
        session.start(mode: "clean")
        for _ in 0..<200 where session.words.text != script.text { try await Task.sleep(for: .milliseconds(10)) }
        #expect(session.words == HeardWords(settled: "Hi Sam.", open: " See you at the station"))
        #expect(shown.count > 1 && zip(shown, shown.dropFirst()).allSatisfy { $1.hasPrefix($0) })
        // The waveform moves.
        #expect(Set(session.levels).count > 3 && session.levels.max()! > 0.4)
        session.stop()
        while result == nil { try await Task.sleep(for: .milliseconds(5)) }
        #expect(result?.heard == script.text)
    }

    @Test func theKeyboardFollowsTheScriptTheAppWasStartedWith() throws {
        let (own, shared) = (UserDefaults(), try #require(UserDefaults(suiteName: "test-\(UUID().uuidString)")))
        let argument = [UserDefaults.argumentDomain: own.volatileDomain(forName: UserDefaults.argumentDomain)]
        defer { own.setVolatileDomain(argument[UserDefaults.argumentDomain]!, forName: UserDefaults.argumentDomain) }
        #expect(SpeechScript.current(in: own, shared: shared) == nil)

        own.setVolatileDomain(["speech_script": "Hello"], forName: UserDefaults.argumentDomain)
        SpeechScript.share(from: own, with: shared)
        own.setVolatileDomain([:], forName: UserDefaults.argumentDomain)
        #expect(SpeechScript.current(in: own, shared: shared)?.text == "Hello")

        // Started again without one.
        SpeechScript.share(from: own, with: shared)
        #expect(SpeechScript.current(in: own, shared: shared) == nil)
    }
}
