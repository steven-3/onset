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
    var curlsQuotes = false
    var isStale = false
    private var staleText = ""

    var text: String { before + after }
    var textBeforeCursor: String? { String((isStale ? staleText : before).suffix(window)) }
    func freeze() { (staleText, isStale) = (before, true) }

    func insertText(_ text: String) {
        selectedText = nil
        before += curlsQuotes ? text.replacingOccurrences(of: "'", with: "’") : text
    }
    func deleteBackward() { if !before.isEmpty { before.removeLast() } }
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
        // The change starts before the part the app shows.
        #expect(live.write("One two three for", to: field, at: 2) == .waiting)
        #expect(field.text == "one two three for")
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
