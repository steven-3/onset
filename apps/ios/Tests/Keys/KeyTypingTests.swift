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
    var rules: FieldRules? = FieldRules()

    func insertText(_ text: String) { send { insert += text } }
    func deleteBackward() { send { if insert.isEmpty { deletes += 1 } else { insert.removeLast() } } }
    func moveCursor(by offset: Int) {}
    /// The app takes the text away.
    func clear() { text = ""; onReport() }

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

    /// Sending a message empties the field. What was swiped into it says nothing about the next one.
    @Test func aSwipeAfterTheMessageWasSentStartsAfresh() async {
        let field = SearchField()
        var now = 100.0
        let typing = KeyTyping(field: field, engine: TypingEngine(vocabulary: [], spelling: nil, data: Desk.data), bar: bench.bar) { now }
        field.onReport = { typing.fieldChanged() }
        typing.fieldChanged()
        typing.press(.swipe(Desk.path("hello"), isFinal: true))
        await turns()
        #expect(field.text == "Hello")
        now += 2
        field.clear()
        now += 2
        typing.press(.swipe(Desk.path("there"), isFinal: true))
        await turns()
        #expect(field.text == "There")
    }

    /// Apple’s keyboard: 1.2 seconds between them still, 1.26 no more.
    @Test(arguments: [(0.1, "Well. "), (0.6, "Well. "), (1.2, "Well. "), (1.26, "Well  ")])
    func twoSpacesMakeAFullStopUnlessTheSecondComesLate(pause: Double, result: String) async {
        let field = SearchField("Well")
        var now = 100.0
        let typing = KeyTyping(field: field, engine: TypingEngine(vocabulary: [], spelling: nil, data: Desk.data), bar: bench.bar) { now }
        field.onReport = { typing.fieldChanged() }
        typing.fieldChanged()
        for _ in 0..<2 {
            typing.press(.space)
            await turns()
            now += pause
        }
        #expect(field.text == result)
    }

    /// A thumb high on the space bar comes with the letters it could have meant. It is a space all the same.
    @Test(arguments: [(0.6, "Well. "), (1.3, "Well  ")])
    func aSpaceCloseToLettersCountsAsOneOfTheTwo(pause: Double, result: String) async {
        for high in [0, 1] {
            let field = SearchField("Well")
            var now = 100.0
            let typing = KeyTyping(field: field, engine: TypingEngine(vocabulary: [], spelling: nil, data: Desk.data), bar: bench.bar) { now }
            field.onReport = { typing.fieldChanged() }
            typing.fieldChanged()
            for index in 0..<2 {
                typing.press(index == high ? .character(" ", candidates: ["v": 0.2]) : .space)
                await turns()
                now += pause
            }
            #expect(field.text == result)
        }
    }

    @Test func aSwipeInAnEmptyFieldShowsItsGuesses() {
        let typing = typing(in: SearchField())
        typing.press(.swipe(Desk.path("hello"), isFinal: false))
        #expect(bench.bar.suggestions.first(where: \.isNext)?.text == "Hello")
        typing.press(.swipe([], isFinal: true))
        #expect(bench.bar.suggestions.isEmpty)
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

    @Test func withoutAutoCorrectionWordsStayAsTyped() async {
        let field = SearchField("Well ")
        let typing = typing(in: field)
        field.onReport = { typing.fieldChanged() }

        // The keyboard opens.
        typing.corrects = false
        typing.readRules()
        typing.fieldChanged()
        await type("teh dont i, ", with: typing)
        #expect(field.text == "Well teh dont i, ")

        // Turned on again, and the keyboard opens once more.
        typing.corrects = true
        typing.readRules()
        await type("teh ", with: typing)
        #expect(field.text == "Well teh dont i, the ")
    }

    @Test(arguments: [FieldRules.Capitals.sentences, .words, .all])
    func withoutAutoCapitalizationOnlyTheUserTurnsShiftOn(asked: FieldRules.Capitals) async {
        let field = SearchField()
        field.rules = FieldRules(capitals: asked)
        let typing = typing(in: field)
        field.onReport = { typing.fieldChanged() }
        var isShifted = true
        typing.onChange = { isShifted = $0.isShifted }

        // The keyboard opens.
        typing.capitalizes = false
        typing.readRules()
        typing.fieldChanged()
        #expect(!isShifted)
        await type("so. ", with: typing)
        #expect(field.text == "so. " && !isShifted)
        typing.press(.shift(isOn: true, isLocked: false))
        #expect(isShifted)
        typing.press(.shift(isOn: false, isLocked: false))

        // Turned on again, and the keyboard opens once more.
        typing.capitalizes = true
        typing.readRules()
        typing.fieldChanged()
        #expect(isShifted)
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
        let typing = KeyTyping(field: field, engine: engine, bar: bench.bar, clock: { 1 })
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

    /// The app tells the keyboard about a change only after two more keys.
    @Test(arguments: [("receive", "Receive"), ("recieve", "Receive")])
    func aSlowAppDoesNotUpsetTheNextLine(typed: String, written: String) async {
        let field = HostTextField()
        let engine = TypingEngine(vocabulary: [], spelling: nil, data: Desk.data)
        var now: TimeInterval = 1
        let typing = KeyTyping(field: field, engine: engine, bar: bench.bar, clock: { now })
        var past = [""]
        func press(_ event: KeyEvent) async {
            now += 0.1
            typing.press(event)
            await turns()
            past.append(field.before)
            field.report(past[max(0, past.count - 3)])
            typing.fieldChanged()
        }
        func type(_ word: String) async {
            for letter in word {
                await press(.character(engine.isShifted ? letter.uppercased() : String(letter), candidates: [:]))
            }
        }
        typing.fieldChanged()
        await type(typed)
        await press(.returnKey)
        await type("we")
        #expect(field.text == written + "\nWe")
    }

    /// Keys, voice and keys again in one sentence. ⌫ deletes, ~word is swiped, and what is spoken
    /// is put in as it is, with the space it needs.
    @Test(arguments: [
        (["lets meet ", "at the station", " then "], "Let’s meet at the station then "),
        (["we saw teh", "red house", " there "], "We saw teh red house there "),
        (["we saw teh ", "red house", "⌫"], "We saw the red hous"),
        (["i wil ", "go hone", " now "], "I will go hone now "),
        (["~hello", "see you", "~tomorrow"], "Hello see you tomorrow"),
        (["~hello", "see you", "⌫"], "Hello see yo"),
        (["so,", "see you", "."], "So, see you."),
        (["see you ", "at noon", "  "], "See you at noon. "),
    ])
    func aVoiceInTheMiddleOfASentence(parts: [String], written: String) async {
        for closes in [true, false] {
            let bench = BarBench()
            bench.bar.handle(.modeChosen("raw"))
            let engine = TypingEngine(vocabulary: [], spelling: nil, data: Desk.data)
            var now = 100.0
            let typing = KeyTyping(field: bench.field, engine: engine, bar: bench.bar) { now }
            func report() async {
                await turns()
                bench.bar.handle(.fieldChanged)
                typing.fieldChanged()
            }
            func press(_ part: String) async {
                if part.hasPrefix("~") {
                    typing.press(.swipe(Desk.path(String(part.dropFirst())), isFinal: true))
                    return await report()
                }
                for letter in part {
                    now += 0.2
                    switch letter {
                    case " ": typing.press(.space)
                    case "⌫": typing.press(.deleteCharacter)
                    default: typing.press(.character(engine.isShifted ? letter.uppercased() : String(letter), candidates: [:]))
                    }
                    await report()
                }
            }
            await report()
            await press(parts[0])
            now += 1
            bench.tapDictate()
            for end in parts[1].indices where parts[1][end] == " " {
                bench.say(String(parts[1][..<end]))
                await report()
            }
            bench.say(parts[1])
            await report()
            if closes {
                bench.voice.last = parts[1]
                bench.bar.handle(.talkPressed)
                bench.bar.handle(.talkReleased)
                await bench.settle()
                await report()
            }
            now += 1
            // Without closing, the next key ends the dictation.
            await press(parts[2])
            if !closes {
                bench.voice.finish(parts[1])
                await bench.settle()
            }
            #expect(bench.field.text == written, "\(closes)")
            #expect(bench.saved?.heard == parts[1])
        }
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

    /// Held, shift counts for a letter that is still down when it lifts. Tapped, to undo the
    /// capital at the start of a sentence, it does not.
    @Test(arguments: [(0.5, "H"), (0.1, "h")])
    func aLetterStillDownWhenShiftLifts(held: TimeInterval, written: String) {
        let field = HostTextField()
        let typing = typing(in: field)
        let touches = KeyTouches(.letters, in: .init(size: CGSize(width: 402, height: 260)))
        touches.onEvent = { typing.press($0) }
        typing.onChange = { touches.follow($0) }
        typing.fieldChanged()

        func middle(_ kind: KeyKind) -> CGPoint {
            let frame = touches.layout.keys[touches.layout.index(of: kind)!].frame
            return CGPoint(x: frame.midX, y: frame.midY)
        }
        touches.began(1, at: middle(.shift), time: 1)
        touches.began(2, at: middle(.character("h")), time: 1.05)
        touches.ended(1, at: middle(.shift), time: 1 + held)
        touches.ended(2, at: middle(.character("h")), time: 1.05 + held)
        #expect(field.text == written)
    }
}
