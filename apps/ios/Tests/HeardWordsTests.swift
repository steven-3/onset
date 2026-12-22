import Testing
@testable import Onset

struct HeardWordsTests {
    private func hear(_ results: [(String, Bool)]) -> HeardWords {
        var words = HeardWords()
        for (text, isFinal) in results { words.hear(text, isFinal: isFinal) }
        return words
    }

    @Test func anOpenResultReplacesTheOneBeforeAndAFinalOneStays() {
        let words = hear([("Hi", false), ("Hi Sam", false), ("Hi, Sam.", true), (" Thanks", false), (" Thanks for", false)])
        #expect(words == HeardWords(settled: "Hi, Sam.", open: " Thanks for"))
        #expect(words.text == "Hi, Sam. Thanks for")
    }

    @Test(arguments: [
        ([" We need", " three."], "We need three."),
        (["We need", "three."], "We need three."),
        (["We need ", "three."], "We need three."),
        (["We need three", "."], "We need three."),
        (["今日は暑い。", "明日も"], "今日は暑い。明日も"),
        (["오늘은 더워요.", "내일도"], "오늘은 더워요. 내일도"),
        (["วันนี้", "ร้อน"], "วันนี้ร้อน"),
        (["Okay.", "", " Bye."], "Okay. Bye."),
    ])
    func partsJoinTheWayTheLanguageWritesThem(_ parts: [String], _ expected: String) {
        #expect(hear(parts.map { ($0, true) }).text == expected)
        // The last part reads the same while it is still open.
        #expect(hear(parts.dropLast().map { ($0, true) } + [(parts.last!, false)]).text == expected)
    }
}
