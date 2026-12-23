import Foundation
import Speech

/// The two recognizers of Apple behind one face: what to give the analyzer, and how to read what
/// it hears.
nonisolated struct SpeechListener: Sendable {
    typealias Hear = @MainActor @Sendable (_ text: String, _ isFinal: Bool) -> Void

    let module: any SpeechModule
    /// Reads results until the analyzer finishes.
    let read: @Sendable (@escaping Hear) async throws -> Void

    init(_ model: SpeechModel) {
        switch model.kind {
        case .transcriber:
            // Without fast results words come in bursts about four seconds apart.
            let transcriber = SpeechTranscriber(
                locale: model.locale, transcriptionOptions: [],
                reportingOptions: [.volatileResults, .fastResults], attributeOptions: [])
            module = transcriber
            read = { hear in
                for try await result in transcriber.results {
                    await hear(String(result.text.characters), result.isFinal)
                }
            }
        case .dictation:
            // Not `.frequentFinalization`: it drops the punctuation between the parts.
            let transcriber = DictationTranscriber(
                locale: model.locale, contentHints: [], transcriptionOptions: [.punctuation],
                reportingOptions: [.volatileResults], attributeOptions: [])
            module = transcriber
            read = { hear in
                for try await result in transcriber.results {
                    await hear(String(result.text.characters), result.isFinal)
                }
            }
        }
    }

    /// An analyzer whose model is loaded. Apple's speech service holds the model, not this process,
    /// and keeps it for a while after the analyzer is gone.
    func analyzer(hints: [String], for kind: SpeechModel.Kind) async throws -> (SpeechAnalyzer, AVAudioFormat) {
        let analyzer = SpeechAnalyzer(
            modules: [module], options: .init(priority: .userInitiated, modelRetention: .lingering))
        if kind == .dictation, !hints.isEmpty {
            // `SpeechTranscriber` ignores these, and Apple allows a hundred.
            let context = AnalysisContext()
            context.contextualStrings[.general] = Array(hints.prefix(100))
            try await analyzer.setContext(context)
        }
        guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(
            compatibleWith: [module], considering: .samples) else {
            throw ListeningProblem.speechUnavailable
        }
        try await analyzer.prepareToAnalyze(in: format)
        return (analyzer, format)
    }
}
