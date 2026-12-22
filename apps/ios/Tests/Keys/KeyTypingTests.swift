import CoreGraphics
import Foundation
import Testing
@testable import Onset

/// A search field in another app. As in iOS, all that is written in one turn of the main queue
/// arrives as one text, and only a return on its own searches.
private final class SearchField: TypingField {
    private(set) var text = ""
    private(set) var searches: [String] = []
    /// After each text that arrives.
    var onReport: () -> Void = {}
    private var deletes = 0, insert = "", isSending = false

    init(_ text: String = "") { self.text = text }

    var textBeforeCursor: String? { text }
    var textAfterCursor: String? { nil }
    var selectedText: String? { nil }
    let fieldID: UUID? = UUID()
    let takesLiveWords = true, isPrivate = false
    let rules: FieldRules? = FieldRules()

    func insertText(_ text: String) { send { insert += text } }
    func deleteBackward() { send { if insert.isEmpty { deletes += 1 } else { insert.removeLast() } } }
    func moveCursor(by offset: Int) {}

    private func send(_ change: () -> Void) {
        change()
        guard !isSending else { return }
        isSending = true
        DispatchQueue.main.async { self.arrive() }
    }

    private func arrive() {
        text = String(text.dropLast(deletes))
        if insert == "\n" { searches.append(text) } else { text += insert.replacing("\n", with: "") }
        (deletes, insert, isSending) = (0, "", false)
        onReport()
    }
}

extension HostTextField: TypingField {
    var rules: FieldRules? { FieldRules() }
    func moveCursor(by offset: Int) {}
}

/// Keys, typing engine, bar and field together, as in the keyboard.
@Suite struct KeyTypingTests {
    private let bench = BarBench()

    private func typing(in field: any TypingField) -> KeyTyping {
        KeyTyping(field: field, engine: TypingEngine(vocabulary: [], spelling: nil, data: Desk.data), bar: bench.bar)
    }

    private func turns() async {
        for _ in 0..<5 { await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } } }
    }

    private func type(_ text: String, with typing: KeyTyping) async {
        for letter in text {
            typing.press(letter == " " ? .space : .character(String(letter), candidates: [:]))
            await turns()
        }
    }

    @Test(arguments: [("we saw teh", "we saw the"), ("cats", "cats")])
    func returnSearchesAlsoWhenItCorrectsTheLastWord(typed: String, searched: String) async {
        let field = SearchField()
        let typing = typing(in: field)
        field.onReport = { typing.fieldChanged() }
        await type(typed, with: typing)
        typing.press(.returnKey)
        await turns()
        #expect(field.searches == [searched])
    }

    @Test func aKeyRightAfterACorrectingReturnStaysBehindIt() async {
        let field = HostTextField()
        field.before = "we saw teh"
        let typing = typing(in: field)
        typing.press(.returnKey)
        typing.press(.character("A", candidates: [:]))
        typing.press(.character("b", candidates: [:]))
        await turns()
        #expect(field.text == "we saw the\nAb")
    }

    /// The field reports the corrected word before the return arrives. That is no news.
    @Test func capsLockOutlivesACorrectingReturn() async {
        let field = HostTextField()
        let engine = TypingEngine(vocabulary: [], spelling: nil, data: Desk.data)
        let typing = KeyTyping(field: field, engine: engine, bar: bench.bar)
        field.before = "WE SAW TEH"
        typing.fieldChanged()
        typing.press(.shift(isOn: true, isLocked: true))
        typing.press(.returnKey)
        #expect(field.text == "WE SAW THE")
        typing.fieldChanged()
        await turns()
        typing.fieldChanged()
        #expect(field.text == "WE SAW THE\n" && engine.isCapsLocked)
    }

    @Test func shiftEndsNoDictation() {
        let typing = typing(in: bench.field)
        bench.tapDictate()
        bench.say("see you")
        typing.press(.shift(isOn: true, isLocked: false))
        #expect(bench.state.isListening && bench.voice.isActive)
        typing.press(.character("A", candidates: [:]))
        #expect(!bench.state.isListening && bench.field.text == "see youA")
    }

    @Test func shiftLeavesUndoWhereItIs() async {
        let typing = typing(in: bench.field)
        await bench.dictate("see you")
        #expect(bench.state.side == .undo)
        typing.press(.shift(isOn: true, isLocked: false))
        #expect(bench.state.side == .undo)
        typing.press(.character("A", candidates: [:]))
        #expect(bench.state.side == nil)
    }

    @Test(arguments: ["", "We work at "]) func heldShiftMakesEveryLetterACapital(before: String) {
        let field = HostTextField()
        field.before = before
        let typing = typing(in: field)
        let touches = KeyTouches(.letters, in: .init(size: CGSize(width: 402, height: 260)))
        touches.onEvent = { typing.press($0) }
        typing.onChange = { touches.follow($0) }
        typing.fieldChanged()

        func middle(_ kind: KeyKind) -> CGPoint {
            let frame = touches.layout.keys[touches.layout.index(of: kind)!].frame
            return CGPoint(x: frame.midX, y: frame.midY)
        }
        func tap(_ letter: Character) {
            touches.began(2, at: middle(.character(String(letter))), time: 1)
            touches.ended(2, at: middle(.character(String(letter))), time: 1)
        }
        touches.began(1, at: middle(.shift), time: 0)
        "nasa".forEach(tap)
        touches.ended(1, at: middle(.shift), time: 2)
        "x".forEach(tap)
        #expect(field.text == before + "NASAx")
    }
}
