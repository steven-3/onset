import Foundation
import Testing
@testable import Onset
import OnsetText

@Suite struct GlanceSaidTests {
    @Test func anActivityOfAnOlderVersionHasTheWordsOfTheEngine() throws {
        let said = try JSONDecoder().decode(DictationActivity.self, from: Data("{}".utf8)).said
        #expect(said.listening == words().listening)
        #expect(said.rewriting == words().rewriting)
        #expect(said.copiedToClipboard == words().copiedToClipboard)
        #expect(said.copied == words().copied)
        #expect(said.copy == words().copy)
    }

    @Test func anActivityKeepsTheWordsItBegan() throws {
        let activity = DictationActivity(said: .init(
            listening: "a", rewriting: "b", copiedToClipboard: "c", copied: "d", copy: "e"))
        #expect(try JSONDecoder().decode(DictationActivity.self, from: JSONEncoder().encode(activity)) == activity)
    }
}
