import Foundation
import OnsetText
import Testing
@testable import Onset

private final class FakeRewriter: Rewriter {
    var isAvailable = true
    var answer: String? = ""
    var delay: Duration = .zero
    private(set) var asked: [RewriteRequest] = []
    private(set) var prepared: [String] = []

    func prepare(instructions: String) { prepared.append(instructions) }
    func rewrite(_ request: RewriteRequest) async throws -> String {
        asked.append(request)
        try await Task.sleep(for: delay)
        guard let answer else { throw ListeningProblem.speechUnavailable }
        return answer
    }
}

@MainActor
struct CleanerTests {
    private let rewriter = FakeRewriter()
    private let heard = "um can you send me the report by friday"

    private func cleaner(_ setup: @escaping () -> Cleaner.Setup = {
        .init(vocabulary: [], smartFormatting: true, language: Locale(identifier: "en-US"))
    }) -> Cleaner {
        Cleaner(rewriter: rewriter, budget: .milliseconds(150), setup: setup)
    }

    private func rules(_ mode: String) async -> String {
        await Cleaner(rewriter: nil) {
            .init(vocabulary: [], smartFormatting: true, language: Locale(identifier: "en-US"))
        }.clean(heard, mode: mode)
    }

    @Test func rulesCleanAndTheModelIsNotAsked() async {
        let text = await cleaner().clean(heard, mode: "clean")
        #expect(text.hasPrefix("Can you send me the report by"))
        #expect(rewriter.asked.isEmpty)
    }

    @Test func aGoodRewriteIsUsed() async {
        rewriter.answer = "Could you send me the report by Friday?"
        #expect(await cleaner().clean(heard, mode: "professional") == "Could you send me the report by Friday?")
    }

    @Test func anythingWrongWithTheModelLeavesTheRulesText() async {
        let expected = await rules("professional")
        #expect(expected.contains("send me the report"))

        rewriter.answer = "I have attached the report. Let me know if you need anything else from me today."
        #expect(await cleaner().clean(heard, mode: "professional") == expected)
        rewriter.answer = nil
        #expect(await cleaner().clean(heard, mode: "professional") == expected)
        rewriter.answer = ""
        #expect(await cleaner().clean(heard, mode: "professional") == expected)

        rewriter.answer = "Could you send me the report by Friday?"
        rewriter.delay = .seconds(5)
        let began = ContinuousClock.now
        #expect(await cleaner().clean(heard, mode: "professional") == expected)
        #expect(ContinuousClock.now - began < .seconds(1))

        (rewriter.delay, rewriter.isAvailable) = (.zero, false)
        #expect(await cleaner().clean(heard, mode: "professional") == expected)
    }

    @Test func theModelIsLoadedOnlyForAModeThatUsesIt() async {
        let cleaner = cleaner()
        cleaner.prepare(mode: "clean")
        #expect(rewriter.prepared.isEmpty)
        cleaner.prepare(mode: "professional")
        rewriter.answer = "Could you send me the report by Friday?"
        _ = await cleaner.clean(heard, mode: "professional")
        // The instructions it was loaded with are the ones it is asked with.
        #expect(rewriter.prepared == rewriter.asked.map(\.instructions))
    }

    @Test func aWordTaughtInBetweenCountsAtOnce() async {
        var words: [Term] = []
        let cleaner = cleaner {
            .init(vocabulary: words, smartFormatting: true, language: Locale(identifier: "en-US"))
        }
        #expect(await !cleaner.clean("ask cooper netties", mode: "clean").contains("Kubernetes"))
        words = [Term(id: "1", term: "Kubernetes", heardAs: ["cooper netties"])]
        #expect(await cleaner.clean("ask cooper netties", mode: "clean").contains("Kubernetes"))
        #expect(cleaner.hints.contains("Kubernetes"))
    }
}
