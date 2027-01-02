import Foundation
import Speech

/// Speech to text with Apple's on-device `SpeechAnalyzer`. The model runs in a system service, so
/// this costs a keyboard extension only a few megabytes.
///
/// `start` returns before the model is loaded. Sound that arrives in the meantime, or while `start`
/// still looks for the language, waits here, so a cold start costs time and never the first words.
final class AppleRecognizer: Recognizer {
    /// The languages when they were last looked up. Asking iOS takes a fifth of a second on a Mac.
    private static var known: SpeechCatalog?

    private let catalog: (Locale) async -> SpeechCatalog
    private var words: AsyncThrowingStream<HeardWords, any Error>.Continuation?
    private var opening: Task<Void, Never>?
    private var reader: Task<Void, any Error>?
    private var analyzer: SpeechAnalyzer?
    private var sound: AsyncStream<AnalyzerInput>.Continuation?
    private var converter: SoundConverter?
    /// Sound from before the model was ready.
    private var early: [Samples] = []
    private var heard = HeardWords()
    private var isReporting = false
    private var isCancelled = false
    private var problem: ListeningProblem?

    init() { catalog = Self.catalog }
    init(catalog: SpeechCatalog) { self.catalog = { _ in catalog } }

    private static func catalog(for language: Locale) async -> SpeechCatalog {
        if let known, known.model(for: language)?.isInstalled == true { return known }
        return await lookUp()
    }

    private static func lookUp() async -> SpeechCatalog {
        let found = await SpeechCatalog.current()
        known = found
        return found
    }

    /// Loads the model for `language`, so that the next dictation shows its first words sooner.
    /// Does nothing when the language is not on the device.
    static func prepare(language: Locale) async {
        guard let found = await lookUp().model(for: language), found.isInstalled,
              let (analyzer, _) = try? await SpeechListener(found.model)
                .analyzer(hints: [], for: found.model.kind) else { return }
        await analyzer.cancelAndFinishNow()
    }

    func start(language: Locale, hints: [String]) async throws -> AsyncThrowingStream<HeardWords, any Error> {
        let found = await catalog(language).model(for: language)
        guard !isCancelled else { throw CancellationError() }
        guard let found, found.isInstalled else {
            (problem, early) = (.languageUnavailable, [])
            throw ListeningProblem.languageUnavailable
        }
        let (stream, words) = AsyncThrowingStream<HeardWords, any Error>
            .makeStream(bufferingPolicy: .bufferingNewest(1))
        self.words = words
        opening = Task { await self.open(found.model, hints) }
        return stream
    }

    func feed(_ samples: Samples) async {
        guard let converter, let sound else {
            if problem == nil, !isCancelled { early.append(samples) }
            return
        }
        guard let buffer = AVAudioPCMBuffer.holding(samples),
              let converted = converter.convert(buffer) else { return }
        sound.yield(AnalyzerInput(buffer: converted))
    }

    func finish() async throws -> HeardWords {
        await opening?.value
        guard let analyzer, let reader, problem == nil else {
            guard heard.text.isEmpty else { return heard }
            throw problem ?? .speechUnavailable
        }
        sound?.finish()
        do {
            try await withTaskCancellationHandler {
                try await analyzer.finalizeAndFinishThroughEndOfInput()
                try await reader.value
            } onCancel: {
                Task { await analyzer.cancelAndFinishNow() }
            }
        } catch where !heard.text.isEmpty {
            // The words so far are worth more than the reason there are no others.
        }
        words?.finish()
        return heard
    }

    func cancel() async {
        isCancelled = true
        early = []
        words?.finish()
        sound?.finish()
        reader?.cancel()
        await analyzer?.cancelAndFinishNow()
    }

    private func open(_ model: SpeechModel, _ hints: [String]) async {
        do {
            let listener = SpeechListener(model)
            let (analyzer, format) = try await listener.analyzer(hints: hints, for: model.kind)
            guard !isCancelled else { return await analyzer.cancelAndFinishNow() }
            guard let converter = SoundConverter(from: .samples, to: format) else {
                throw ListeningProblem.speechUnavailable
            }
            reader = Task {
                do {
                    try await listener.read { pieces, isFinal in self.hear(pieces, isFinal) }
                } catch {
                    self.fail(error)
                    throw error
                }
            }
            let (input, sound) = AsyncStream<AnalyzerInput>.makeStream()
            try await analyzer.start(inputSequence: input)
            guard !isCancelled else { return await analyzer.cancelAndFinishNow() }
            (self.analyzer, self.sound, self.converter) = (analyzer, sound, converter)
            let waiting = early
            early = []
            for samples in waiting { await feed(samples) }
        } catch {
            fail(error)
        }
    }

    private func fail(_ error: any Error) {
        guard !isCancelled, problem == nil else { return }
        problem = error as? ListeningProblem ?? .speechUnavailable
        // iOS may have removed the language.
        Self.known = nil
        early = []
        words?.finish(throwing: problem)
    }

    /// The analyzer hands over a second of speech as a burst of results, one per piece of a word.
    /// Reporting them together spares the text field a dozen edits and half words like "bud".
    private func hear(_ pieces: [HeardWords.Piece], _ isFinal: Bool) {
        heard.hear(pieces, isFinal: isFinal)
        guard !isReporting else { return }
        isReporting = true
        Task {
            try? await Task.sleep(for: .milliseconds(20))
            isReporting = false
            words?.yield(heard)
        }
    }
}

extension HeardWords {
    /// Takes in a result. An open one replaces the open one before it; a final one settles it.
    mutating func hear(_ pieces: [Piece], isFinal: Bool) {
        var next = pieces.filter { !$0.text.isEmpty }
        if settledPieces.isEmpty, let first = next.first {
            next[0].text = String(first.text.trimmingPrefix(while: \.isWhitespace))
        }
        if let last = settledPieces.last, let first = next.first {
            next[0].text = Self.gap(last.text, first.text) + first.text
        }
        if isFinal { settledPieces += next }
        openPieces = isFinal ? [] : next
    }

    mutating func hear(_ text: String, isFinal: Bool) { hear([Piece(text: text)], isFinal: isFinal) }

    /// The recognizer usually brings the space along. This adds it where it did not, in the
    /// scripts that put one between sentences.
    private static func gap(_ before: String, _ next: String) -> String {
        guard let last = before.last, let first = next.first,
              !last.isWhitespace, first.isLetter || first.isNumber,
              usesSpaces(last), usesSpaces(first) else { return "" }
        return " "
    }

    private static func usesSpaces(_ character: Character) -> Bool {
        guard let scalar = character.unicodeScalars.first?.value else { return false }
        // Up to the Indic scripts, before Thai, and Korean.
        return scalar < 0x0E00 || (0xAC00...0xD7A3).contains(scalar)
    }
}
