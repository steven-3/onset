import Foundation
import OnsetText
import Testing
@testable import Onset

/// A name that is put right in the text field after a dictation.
@MainActor
struct BarLearningTests {
    let bench = BarBench()
    var bar: BarModel { bench.bar }
    var field: HostTextField { bench.field }

    /// What the field shows now. "|" is the cursor.
    private func show(_ text: String) {
        let sides = text.components(separatedBy: "|")
        (field.before, field.after) = (sides[0], sides[1])
        bar.handle(.fieldChanged)
    }

    private func dictate() async {
        await bench.dictate("i met Katelyn today")
        #expect(field.text == "I met Katelyn today.")
        bench.clock.pass(12)
        #expect(bench.state == .rest)
    }

    @Test func aNameIsLearnedOnceTheCursorHasLeftItAndCanBeForgotten() async throws {
        await dictate()
        show("I met Kat| today.")
        show("I met Kaitlyn| today.")
        #expect(bench.state == .rest && bench.vocabulary.load().isEmpty)
        show("I met Kaitlyn today.|")
        let learned = try #require(bench.vocabulary.load().first)
        #expect(learned.term == "Kaitlyn" && learned.heardAs == ["Katelyn"])
        #expect(bench.state == .notice(.learned(LearnedName(term: learned))))
        #expect(bench.announced.last?.hasPrefix("Learned Kaitlyn") == true)
        // The next key leaves it there to be read.
        bar.handle(.typed)
        #expect(bench.state == .notice(.learned(LearnedName(term: learned))))
        bar.handle(.noticeTapped)
        #expect(bench.state == .rest && bench.vocabulary.load().isEmpty)
    }

    @Test func undoLeavesWhatWasKnownBefore() async throws {
        let known = Term(id: "k", term: "Kaitlyn", heardAs: ["Caitlin"])
        try bench.vocabulary.save([known])
        await dictate()
        show("I met Kaitlyn today.|")
        #expect(bench.vocabulary.load().map(\.heardAs) == [["Caitlin", "Katelyn"]])
        bar.handle(.noticeTapped)
        #expect(bench.vocabulary.load() == [known])
    }

    @Test func itGoesByItself() async {
        await dictate()
        show("I met Kaitlyn today.|")
        bench.clock.pass(9)
        #expect(bench.state == .rest && bench.vocabulary.load().count == 1)
    }

    enum Reason: CaseIterable { case off, historyOff, privateField, tooLate, otherField, keyboardWentAway, otherWord }

    @Test(arguments: Reason.allCases) func nothingIsLearned(_ reason: Reason) async {
        switch reason {
        case .off: bench.preferences.learnFromEdits = false
        case .historyOff: bench.preferences.saveHistory = false
        case .privateField: field.isPrivate = true
        default: break
        }
        await dictate()
        switch reason {
        case .tooLate: bench.clock.pass(200)
        case .otherField: field.fieldID = UUID()
        case .keyboardWentAway:
            bar.handle(.hidden)
            bar.handle(.appeared(hasFullAccess: true))
        default: break
        }
        show(reason == .otherWord ? "I saw Katelyn today.|" : "I met Kaitlyn today.|")
        #expect(bench.state == .rest && bench.vocabulary.load().isEmpty)
    }

    @Test func aDictationIsNotInterrupted() async {
        await dictate()
        bench.tapDictate()
        bench.voice.phase = .listening
        show("I met Kaitlyn today.|")
        #expect(bench.state.talk != nil && bench.vocabulary.load().isEmpty)
    }

    @Test func aFileThatCannotBeReadIsNotWrittenOver() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        try Data("half a fi".utf8).write(to: file)
        #expect(throws: (any Error).self) { try Vocabulary(file: file).put(Term(id: "a", term: "A", heardAs: [])) }
        #expect(try String(contentsOf: file, encoding: .utf8) == "half a fi")
    }
}
