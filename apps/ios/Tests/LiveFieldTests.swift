import Foundation
import Testing
@testable import Onset

/// A text field in another app, with the ways real ones differ from what was asked of them.
final class FakeField: FieldAccess {
    var before = ""
    var after = ""
    var selectedText: String?
    var fieldID: UUID? = UUID()
    /// How much of the text the app shows a keyboard.
    var window = Int.max
    var showsOnlyTheSentence = false
    var curlsQuotes = false
    var isStale = false
    private var staleText = ""

    var text: String { before + after }
    var textBeforeCursor: String? {
        let text = isStale ? staleText : before
        return String((showsOnlyTheSentence ? text.currentSentence : text).suffix(window))
    }
    var textAfterCursor: String? { after }
    func freeze() { (staleText, isStale) = (before, true) }

    func insertText(_ text: String) {
        selectedText = nil
        before += curlsQuotes ? text.replacingOccurrences(of: "'", with: "’") : text
    }
    func deleteBackward() { if selectedText != nil { selectedText = nil } else { before.backspace() } }
}

struct LiveFieldTests {
    private func dictate(
        _ steps: [String], into field: FakeField
    ) -> (LiveField, LiveField.Write) {
        var live = LiveField(field: field, allowsLive: true)
        var last = LiveField.Write.written
        for (index, step) in steps.enumerated() {
            last = live.write(step, to: field, at: Double(index))
        }
        return (live, last)
    }

    @Test func liveWordsBecomeTheCleanText() {
        let field = FakeField()
        let (_, last) = dictate(
            ["um can", "um can we meat", "um can we meet at two", "Can we meet at 2?"], into: field)
        #expect(last == .written)
        #expect(field.text == "Can we meet at 2?")
    }

    @Test func whatTheUserWroteStays() {
        let field = FakeField()
        (field.before, field.after) = ("Hi Sam,", " Thanks")
        _ = dictate(["see you", "see you soon", "See you soon."], into: field)
        #expect(field.text == "Hi Sam, See you soon. Thanks")
    }

    @Test func undoLeavesTheFieldAsItWas() {
        let field = FakeField()
        field.before = "Hi"
        var (live, _) = dictate(["there"], into: field)
        #expect(live.write("", to: field, at: 9) == .written)
        #expect(field.text == "Hi")
    }

    @Test(arguments: ["Hi there", "", "completely different"])
    func nothingIsDeletedOnceTheUserChangedTheField(_ now: String) {
        let field = FakeField()
        var (live, _) = dictate(["see you"], into: field)
        field.before = now
        #expect(live.write("See", to: field, at: 10) == .waiting)
        #expect(live.write("See", to: field, at: 10.6) == .lost)
        #expect(live.write("See you", to: field, at: 11) == .lost)
        #expect(field.text == now)
    }

    @Test func anotherFieldIsNeverTouched() {
        let field = FakeField()
        var (live, _) = dictate(["see you"], into: field)
        field.fieldID = UUID()
        #expect(live.write("See you.", to: field, at: 5) == .lost)
        #expect(field.text == "see you")
    }

    @Test func aFieldThatReportsLateIsWaitedFor() {
        let field = FakeField()
        var live = LiveField(field: field, allowsLive: true)
        field.freeze()
        #expect(live.write("see", to: field, at: 0) == .written)
        #expect(live.write("see you", to: field, at: 0.1) == .waiting)
        field.isStale = false
        #expect(live.write("see you", to: field, at: 0.2) == .written)
        #expect(field.text == "see you")
    }

    @Test func aFieldThatShowsLittleIsChangedOnlyWhereItShows() {
        let field = FakeField()
        field.window = 8
        var (live, _) = dictate(["one two three four"], into: field)
        #expect(live.write("one two three for", to: field, at: 1) == .written)
        #expect(field.text == "one two three for")
        // The change starts before the part the app shows, so that part goes first.
        #expect(live.write("One two three for", to: field, at: 2) == .waiting)
        #expect(field.text == "one two t" && live.isCut)
        #expect(live.write("One two three for", to: field, at: 3) == .waiting)
        #expect(live.write("One two three for", to: field, at: 4) == .written)
        #expect(field.text == "One two three for" && !live.isCut)
    }

    /// Writes as the bar does, every 50 ms, until it is done or lost.
    private func finish(_ live: inout LiveField, _ text: String, in field: FakeField) -> LiveField.Write {
        for step in 0..<100 {
            let result = live.write(text, to: field, at: 10 + Double(step) * 0.05, isLast: true)
            if result != .waiting { return result }
        }
        return .waiting
    }

    @Test(arguments: [(6, false), (Int.max, true)])
    func severalSentencesAreCleanedWhereTheAppShowsOnlyTheEnd(window: Int, sentence: Bool) {
        let field = FakeField()
        (field.before, field.window, field.showsOnlyTheSentence) = ("Dear all, ", window, sentence)
        var (live, _) = dictate(["um hello Sam. No. No. No. I am late"], into: field)
        #expect(finish(&live, "Hello Sam. No. No. No. I’m late.", in: field) == .written)
        #expect(field.text == "Dear all, Hello Sam. No. No. No. I’m late.")
        #expect(finish(&live, "", in: field) == .written)
        #expect(field.text == "Dear all, ")
    }

    @Test func aReportFromBeforeTheLastCutDeletesNothing() {
        let field = FakeField()
        field.window = 3
        var (live, _) = dictate(["ha ha ha ha"], into: field)
        field.window = 6
        field.freeze()
        #expect(live.write("Ho", to: field, at: 5) == .waiting)
        let left = field.text
        #expect(live.write("Ho", to: field, at: 5.1) == .waiting)
        #expect(field.text == left)
        field.isStale = false
        #expect(finish(&live, "Ho", in: field) == .written)
        #expect(field.text == "Ho")
    }

    @Test(arguments: ["um hello Sam. x", "", "Another message"])
    func nothingOfTheUsersGoesWhenTheyChangeTheFieldHalfWay(_ now: String) {
        let field = FakeField()
        field.showsOnlyTheSentence = true
        var (live, _) = dictate(["um hello Sam. I am late"], into: field)
        #expect(live.write("Hello Sam. I am late.", to: field, at: 5) == .waiting)
        #expect(field.text == "um hello Sam. ")
        field.before = now
        #expect(finish(&live, "Hello Sam. I am late.", in: field) == .lost)
        #expect(field.text == now && live.isCut)
    }

    @Test func aFieldThatShowsNothingForAMomentIsWaitedForHalfWay() {
        let field = FakeField()
        field.showsOnlyTheSentence = true
        var (live, _) = dictate(["um hello Sam. I am late"], into: field)
        #expect(live.write("Hello Sam. I am late.", to: field, at: 5) == .waiting)
        field.window = 0
        #expect(live.write("Hello Sam. I am late.", to: field, at: 5.2) == .waiting)
        field.window = .max
        #expect(live.write("Hello Sam. I am late.", to: field, at: 5.4) == .written)
        #expect(field.text == "Hello Sam. I am late.")
    }

    @Test func aSelectionBehindOurWordsIsNotDeletedWithThem() {
        let field = FakeField()
        var (live, _) = dictate(["see you"], into: field)
        field.selectedText = "mine"
        #expect(finish(&live, "", in: field) == .lost)
        #expect(field.selectedText == "mine" && field.text == "see you")
    }

    @Test(arguments: ["नमस्ते हिन्दी", "สวัสดีครับที่นี่"])
    func aCharacterThatABackspaceWouldSplitIsNeverDeleted(_ words: String) {
        let field = FakeField()
        var (live, _) = dictate([words], into: field)
        #expect(live.write("", to: field, at: 5) == .lost)
        #expect(field.text == words)
    }

    @Test func theLastTextKeepsItsDistanceFromTheWordBehindIt() {
        let field = FakeField()
        (field.before, field.after) = ("Hi ", "there")
        var (live, _) = dictate(["see you"], into: field)
        #expect(field.text == "Hi see youthere")
        #expect(finish(&live, "See you.", in: field) == .written)
        #expect(field.text == "Hi See you. there")
        #expect(finish(&live, "", in: field) == .written)
        #expect(field.text == "Hi there")
    }

    @Test(arguments: [("你好", "世界", "再见"), ("สวัสดี", "ครับ", "คน")])
    func scriptsWithoutSpacesGetNone(before: String, after: String, words: String) {
        let field = FakeField()
        (field.before, field.after) = (before, after)
        var live = LiveField(field: field, allowsLive: true)
        #expect(finish(&live, words, in: field) == .written)
        #expect(field.text == before + words + after)
    }

    @Test func curlyQuotesTheAppMadeAreStillOurs() {
        let field = FakeField()
        field.curlsQuotes = true
        let (_, last) = dictate(["i'm late", "I'm late."], into: field)
        #expect(last == .written)
        #expect(field.text == "I’m late.")
    }

    @Test func emojiAndAccentsCountAsOneCharacter() {
        let field = FakeField()
        field.before = "👩‍👩‍👧"
        _ = dictate(["cafe\u{301} 👍🏽", "café?"], into: field)
        #expect(field.text == "👩‍👩‍👧 café?")
    }

    @Test func aSelectionWaitsForTheEnd() {
        let field = FakeField()
        field.selectedText = "old"
        #expect(!LiveField(field: field, allowsLive: true).writesLive)
        field.selectedText = nil
        #expect(LiveField(field: field, allowsLive: true).writesLive)
        #expect(!LiveField(field: field, allowsLive: false).writesLive)
    }
}
