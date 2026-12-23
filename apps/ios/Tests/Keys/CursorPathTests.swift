import Testing
@testable import Onset

@Suite struct CursorPathTests {
    /// Where the cursor stands after the moves, as "before|after".
    private func moved(_ text: String, _ moves: (inout CursorPath) -> [Int]) -> String {
        let parts = text.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
        var path = CursorPath(before: parts[0], after: parts[1])
        let whole = parts[0] + parts[1], end = moves(&path).reduce(parts[0].utf16.count, +)
        let index = whole.utf16.index(whole.startIndex, offsetBy: min(max(0, end), whole.utf16.count))
        return whole[..<index] + "|" + whole[index...]
    }

    @Test func sidewaysCountsCharacters() {
        #expect(moved("one two|") { [$0.move(by: -3), $0.move(by: 1)] } == "one t|wo")
        // One step over a character that iOS counts as four.
        #expect(moved("a👍🏽|b") { [$0.move(by: -1)] } == "a|👍🏽b")
    }

    @Test func sidewaysGoesOnBeyondWhatIOSShows() {
        var path = CursorPath(before: "ab", after: "")
        #expect(path.move(by: -5) == -5)
        #expect(path.move(by: 9) == 9)
    }

    @Test func upAndDownKeepTheColumn() {
        let text = "one two three\nsix\neleven twelve|"
        #expect(moved(text) { [$0.move(lines: -1)] } == "one two three\nsix|\neleven twelve")
        #expect(moved(text) { [$0.move(lines: -1), $0.move(lines: -1)] } == "one two three|\nsix\neleven twelve")
        #expect(moved(text) { [$0.move(lines: -2), $0.move(lines: 2)] } == text)
        #expect(moved("ab|cd\nefgh") { [$0.move(lines: 1)] } == "abcd\nef|gh")
        #expect(moved("ab|cd\nefgh") { [$0.move(lines: -1)] } == "|abcd\nefgh")
        #expect(moved("abcd\nef|gh") { [$0.move(lines: 1)] } == "abcd\nefgh|")
    }

    @Test func aLongParagraphHasLinesToo() {
        let line = "seven words that fill a line of text ok "
        let result = moved(line + line + "end|") { [$0.move(lines: -1)] }
        #expect(result == line + "sev|en words that fill a line of text ok end")
    }

    @Test func anEdgeOfTheParagraphLeadsToTheNextOne() {
        var top = CursorPath(before: "", after: "text"), end = CursorPath(before: "text", after: "")
        #expect(top.move(lines: -1) == -1 && end.move(lines: 1) == 1)
    }
}
