import Foundation
import OnsetText

/// Turns what was heard into the text to insert: Onset's rules, and for the modes that rewrite,
/// a language model on the device when there is one. The rules text is always ready first, so a
/// model that is slow, missing or wrong costs nothing but its two seconds.
final class Cleaner {
    struct Setup: Equatable {
        var vocabulary: [Term]
        var smartFormatting: Bool
        var language: Locale
    }

    private let setup: () -> Setup
    private let rewriter: (any Rewriter)?
    private let budget: Duration
    private var built: (setup: Setup, engine: TextEngine)?

    /// Without a rewriter the rules do all the work. Without a setup it is what the user saved.
    init(
        rewriter: (any Rewriter)?, budget: Duration = .seconds(2),
        setup: (() -> Setup)? = nil
    ) {
        (self.rewriter, self.budget, self.setup) = (rewriter, budget, setup ?? { Self.saved() })
    }

    /// Words the recognizer should expect.
    var hints: [String] { engine.hints() }

    /// Call when a dictation starts, so that the model is loaded by the time it ends.
    func prepare(mode: String) {
        guard let rewriter, rewriter.isAvailable,
              let request = engine.rewriteRequest(heard: "words", mode: mode) else { return }
        rewriter.prepare(instructions: request.instructions)
    }

    func cleanByRules(_ heard: String, mode: String) -> String { engine.clean(heard: heard, mode: mode).text }

    func clean(_ heard: String, mode: String) async -> String {
        let engine = engine
        let rules = engine.clean(heard: heard, mode: mode).text
        // The model gets the cleaned words: Apple's leaves an "um" standing when it sees one.
        guard let rewriter, rewriter.isAvailable,
              let request = engine.rewriteRequest(heard: rules, mode: mode) else { return rules }
        let answer = await DictationSession.within(budget) { try? await rewriter.rewrite(request) } ?? nil
        return answer.flatMap {
            engine.acceptRewrite(source: request.source, answer: $0, mode: mode)
        } ?? rules
    }

    /// Building one compiles the whole vocabulary, so it is kept until something it was built from
    /// changes.
    private var engine: TextEngine {
        let now = setup()
        if let built, built.setup == now { return built.engine }
        let engine = TextEngine(
            vocabulary: now.vocabulary, smartFormatting: now.smartFormatting,
            language: now.language.identifier(.bcp47))
        built = (now, engine)
        return engine
    }

    static func saved() -> Setup {
        let preferences = Preferences()
        return Setup(
            vocabulary: Vocabulary().load(), smartFormatting: preferences.smartFormatting,
            language: preferences.language)
    }
}
