import OnsetText
import Testing
@testable import Onset

/// See `Tests/BrokenEngineTests`: a trap in the text engine, here on its way through the app.
@Suite(.enabled(if: textEngineLanguage == "blood"))
struct BrokenEngineTests {
    @Test func theAppShowsAndSavesWhatItHeard() async throws {
        let scratch = Scratch()
        let cleaner = Cleaner(rewriter: nil) {
            .init(vocabulary: [], smartFormatting: true, language: .init(identifier: "en-US"))
        }
        let session = FakeSession()
        var copied: String?
        let talk = AppTalk(.init(
            session: session, clean: { await cleaner.clean($0, mode: $1) },
            copy: { copied = $0; return true }, tick: .milliseconds(2)),
            library: scratch.library, settings: scratch.settings)
        func say(_ heard: String) async throws {
            talk.start()
            session.words = HeardWords(settled: heard)
            await talk.restore(try #require(talk.cancel()))
        }
        let heard = "um send \u{F8FF}trap it"
        try await say(heard)
        #expect(talk.outcome?.shown == heard && copied == heard)
        #expect(scratch.history.all().map(\.text) == [heard])
        try await say("um send it")
        #expect(talk.outcome?.shown == "send it")
    }
}
