import FoundationModels
import OnsetText

/// A language model that edits text.
protocol Rewriter: AnyObject {
    var isAvailable: Bool { get }
    /// Loads the model. The first answer after a while takes many seconds without it.
    func prepare(instructions: String)
    func rewrite(_ request: RewriteRequest) async throws -> String
}

/// Apple Intelligence, on this device.
final class AppleRewriter: Rewriter {
    /// Apple's setting for turning the user's own text into other text.
    private let model = SystemLanguageModel(guardrails: .permissiveContentTransformations)
    private var ready: (instructions: String, session: LanguageModelSession)?

    /// The switch in Settings.
    private let isWanted: () -> Bool

    init(isWanted: @escaping () -> Bool = { true }) { self.isWanted = isWanted }

    var isAvailable: Bool { isWanted() && model.isAvailable }

    func prepare(instructions: String) {
        guard ready?.instructions != instructions else { return }
        let session = LanguageModelSession(model: model, instructions: instructions)
        session.prewarm()
        ready = (instructions, session)
    }

    func rewrite(_ request: RewriteRequest) async throws -> String {
        // A session remembers what it was asked before, so each serves one dictation.
        let session = ready.flatMap { $0.instructions == request.instructions ? $0.session : nil }
            ?? LanguageModelSession(model: model, instructions: request.instructions)
        ready = nil
        return try await session.respond(
            to: request.prompt, options: GenerationOptions(samplingMode: .greedy)).content
    }
}
