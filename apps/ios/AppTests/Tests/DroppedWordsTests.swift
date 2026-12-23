import OnsetText
import Testing
@testable import Onset

struct DroppedWordsTests {
    private func struck(_ mode: String) -> [String] {
        let example = modes().first { $0.id == mode }?.example ?? ""
        return SaidWord.compare(said: ModeSample.said, written: example).filter(\.isDropped).map(\.text)
    }

    @Test func eachModeStrikesOutWhatItLeavesOut() {
        #expect(struck("clean") == ["Um,", "like,"])
        #expect(struck("casual") == ["Um,", "like,"])
        #expect(struck("professional") == ["Um,", "like,"])
        #expect(struck("prompt") == ["Um,", "can", "we,", "like,"])
    }

    @Test func wordsKeptAsSpokenAreNotStruckOut() {
        let words = SaidWord.compare(said: ModeSample.said, written: "um can we like move the meeting to two PM")
        #expect(words.allSatisfy { !$0.isDropped })
    }

    @Test func theSentenceStaysWhole() {
        for mode in modes() {
            let words = SaidWord.compare(said: ModeSample.said, written: mode.example ?? "")
            #expect(words.map(\.text).joined(separator: " ") == ModeSample.said)
        }
    }

    @Test func theExamplesAreWhatTheEngineWrites() {
        let engine = TextEngine(vocabulary: [], smartFormatting: true, language: "en-US")
        for mode in modes() where !mode.rewrites {
            #expect(engine.clean(heard: ModeSample.said, mode: mode.id).text == mode.example)
        }
    }
}
