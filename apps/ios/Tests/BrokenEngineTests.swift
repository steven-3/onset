import Foundation
import OnsetText
import Testing
@testable import Onset

/// A fault in the text engine must not cost the user a word. A debug build of its Swift side lets a
/// text with this mark in it trap in Blood, for real. A panic in the Rust library ends the program.
private nonisolated let trap = "\u{F8FF}trap"

@Suite(.enabled(if: textEngineLanguage == "blood"))
@MainActor
struct BrokenEngineTests {
    private let kubernetes = Term(id: "1", term: "Kubernetes", heardAs: ["cooper netties"])

    @Test func everyCallHasAnAnswerThatLosesNothing() {
        let engine = TextEngine(vocabulary: [], smartFormatting: true, language: "en-US")
        let heard = "um send \(trap) the report"
        #expect(engine.clean(heard: heard, mode: "clean") == CleanText(text: heard, matchedTerms: []))
        #expect(engine.clean(heard: "um send it", mode: trap).text == "um send it")
        #expect(engine.rewriteRequest(heard: heard, mode: "professional") == nil)
        #expect(engine.acceptRewrite(source: "send it", answer: heard, mode: "professional") == nil)
        #expect(learnCorrection(inserted: heard, edited: "send the reports") == nil)
        // The next dictation is written as ever.
        #expect(engine.clean(heard: "um send the report", mode: "clean").text == "Send the report")
    }

    @Test func wordsTheEngineCannotTakeLeaveTheRulesAtWork() {
        let broken = Term(id: "2", term: trap, heardAs: [])
        let engine = TextEngine(vocabulary: [kubernetes, broken], smartFormatting: true, language: "en-US")
        #expect(engine.clean(heard: "um ask cooper netties", mode: "clean").text == "Ask cooper netties")
        #expect(engine.hints().isEmpty)
    }

    /// Without any engine at all, as when even the rules cannot be built.
    @Test func withoutAnEngineTheWordsStayAsHeard() {
        let engine = TextEngine(vocabulary: [], smartFormatting: true, language: trap)
        #expect(engine.clean(heard: "um send it", mode: "clean").text == "um send it")
        #expect(engine.hints().isEmpty && engine.rewriteRequest(heard: "send it", mode: "professional") == nil)
    }

    @Test func theKeyboardWritesWhatItHeard() async {
        let bench = BarBench()
        let cleaner = Cleaner(rewriter: nil) {
            .init(vocabulary: [], smartFormatting: true, language: Locale(identifier: "en-US"))
        }
        bench.rewrite = { await cleaner.clean($0, mode: "clean") }
        await bench.dictate("um send \(trap) it")
        #expect(bench.field.text == "um send \(trap) it")
        #expect(bench.state == .inserted())
        #expect(bench.saved?.heard == "um send \(trap) it" && bench.saved?.delivered == true)
        bench.field.before = ""
        await bench.dictate("um send it")
        #expect(bench.field.text == "Send it")
    }

    @Test func aTrapInAnyThreadIsItsOwn() async {
        let engine = TextEngine(vocabulary: [kubernetes], smartFormatting: true, language: "en-US")
        await withTaskGroup(of: Bool.self) { group in
            for n in 0..<200 {
                group.addTask { @concurrent in
                    let heard = n.isMultiple(of: 2) ? "um \(trap)" : "um ask cooper netties"
                    return engine.clean(heard: heard, mode: "clean").text == (n.isMultiple(of: 2) ? heard : "Ask Kubernetes")
                }
            }
            for await isRight in group { #expect(isRight) }
        }
    }
}
