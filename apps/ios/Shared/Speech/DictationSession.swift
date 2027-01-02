import Foundation
import Observation

/// One dictation at a time: opens the microphone, reports the words as they come, and ends with
/// the clean text. Whatever goes wrong after the first word, the words heard so far are finished
/// and delivered, never dropped.
@Observable
final class DictationSession {
    enum Phase: Equatable {
        case idle
        /// The microphone is opening. Nothing said now is heard yet.
        case starting
        case listening
        case finishing
        case failed(ListeningProblem)
    }

    struct Parts {
        var source: () -> any AudioSource
        var recognizer: () -> any Recognizer
        var language: () -> Locale = { .current }
        var hints: () -> [String] = { [] }
        var clean: (_ heard: String, _ mode: String) async -> String
        /// How long the recognizer gets for its last words before the ones already shown are used.
        var finishBudget: Duration = .seconds(4)
        /// How long an open microphone may deliver only zeros.
        var silenceBudget: TimeInterval = 2.5
        var longest: TimeInterval = 600
        /// The longest wait after Stop for a word that is still being spoken. Of a word that is cut
        /// 100 ms short the recognizer still makes the word, and from 200 ms on it is missing.
        var tail: Duration = .milliseconds(300)
        /// For "Write only my voice": leaves out what other people say. Nothing when that is off.
        var ownVoice: () -> OwnVoice? = { nil }
        /// The longest wait for it after Stop. It works while the recognizer hears its last words.
        var ownVoiceBudget: Duration = .milliseconds(150)
        /// The microphone is heard. What the end of the dictation needs can be loaded now, without
        /// holding up its start.
        var onSound: () -> Void = {}
    }

    private(set) var phase = Phase.idle
    private(set) var words = HeardWords()
    /// The loudness of the last moments, 0...1, one for every 50 ms, newest last.
    private(set) var levels: [Float] = []
    private(set) var seconds: Double = 0

    @ObservationIgnored var onWords: ((String) -> Void)?
    @ObservationIgnored var onFinish: ((DictationResult) -> Void)?

    /// How long the recognizer of the last dictation took to start.
    @ObservationIgnored private(set) var recognizerReady: Duration?

    @ObservationIgnored private let parts: Parts
    @ObservationIgnored private var run: Run?
    /// The dictation before this one giving back the microphone. There is only one to open.
    @ObservationIgnored private var closing: Task<Void, Never>?

    private final class Run {
        var mode: String
        let source: any AudioSource
        let recognizer: any Recognizer
        let began = ContinuousClock.now
        var pump: Task<Void, Never>?
        /// The start of the recognizer.
        var recognition: Task<Void, Never>?
        var reader: Task<Void, Never>?
        var ending = false
        var meter = LoudnessMeter()
        var leveler = Leveler()
        let ownVoice: OwnVoice?
        /// The words of everybody.
        var heard = HeardWords()
        init(mode: String, source: any AudioSource, recognizer: any Recognizer, ownVoice: OwnVoice?) {
            (self.mode, self.source, self.recognizer, self.ownVoice) = (mode, source, recognizer, ownVoice)
        }
    }

    init(_ parts: Parts) { self.parts = parts }

    static let levelCount = 64
    var isActive: Bool { run != nil }

    func start(mode: String) {
        guard run == nil else { return }
        let run = Run(mode: mode, source: parts.source(), recognizer: parts.recognizer(), ownVoice: parts.ownVoice())
        self.run = run
        run.ownVoice?.onChange = { [weak self, weak run] in
            guard let self, let run, self.run === run, !run.ending, !run.heard.text.isEmpty else { return }
            show(run)
        }
        words = HeardWords()
        levels = []
        seconds = 0
        recognizerReady = nil
        phase = .starting
        run.pump = Task { await self.listen(run) }
    }

    func change(mode: String) { run?.mode = mode }

    /// The user is done talking.
    func stop() {
        guard let run, !run.ending else { return }
        end(run, problem: nil)
    }

    /// The user does not want these words.
    /// Returns what was heard, for whoever keeps it.
    @discardableResult
    func cancel() -> String {
        guard let run else { return "" }
        run.ending = true
        self.run = nil
        phase = .idle
        run.pump?.cancel()
        run.reader?.cancel()
        closing = Task {
            await run.source.stop()
            await run.recognizer.cancel()
        }
        return words.text
    }

    /// Forgets a problem the user has seen.
    func dismiss() {
        if case .failed = phase { phase = .idle }
    }

    private func listen(_ run: Run) async {
        do {
            if let closing { await Self.within(.seconds(1)) { await closing.value } }
            guard self.run === run, !run.ending else { return }
            // Both at once. The user waits for the microphone alone: the recognizer keeps the sound that
            // comes before it is ready.
            run.recognition = Task { await self.startRecognizer(run) }
            let sound = try await run.source.start()
            guard self.run === run, !run.ending else { return await run.source.stop() }

            var isSilent = true
            for try await samples in sound {
                guard self.run === run else { return }
                let isFirst = phase == .starting
                if isFirst { phase = .listening }
                seconds += Double(samples.count) / 16_000
                append(run.meter.levels(of: samples))
                run.ownVoice?.hear(samples)
                if run.ownVoice?.othersBegan() == true { run.leveler.holdBack() }
                await run.recognizer.feed(run.leveler.level(samples))
                if isFirst { parts.onSound() }
                if isSilent, samples.contains(where: { $0 != 0 }) { isSilent = false }
                if isSilent, seconds > parts.silenceBudget { throw ListeningProblem.silent }
                if seconds > parts.longest, !run.ending { end(run, problem: nil) }
            }
            // The microphone closed and nobody asked for it.
            if self.run === run, !run.ending { end(run, problem: .interrupted) }
        } catch is CancellationError {
        } catch {
            fail(run, error)
        }
    }

    private func startRecognizer(_ run: Run) async {
        do {
            let heard = try await run.recognizer.start(language: parts.language(), hints: parts.hints())
            guard self.run === run else { return await run.recognizer.cancel() }
            recognizerReady = .now - run.began
            run.reader = Task { await self.read(heard, run) }
        } catch is CancellationError {
        } catch {
            fail(run, error)
        }
    }

    private func read(_ heard: AsyncThrowingStream<HeardWords, any Error>, _ run: Run) async {
        do {
            for try await next in heard {
                guard self.run === run else { return }
                run.heard = next
                show(run)
            }
        } catch is CancellationError {
        } catch {
            fail(run, error)
        }
    }

    private func show(_ run: Run) {
        words = run.ownVoice?.verdict.words(run.heard) ?? run.heard
        onWords?(words.text)
    }

    private func fail(_ run: Run, _ error: any Error) {
        guard self.run === run, !run.ending else { return }
        end(run, problem: error as? ListeningProblem ?? .failed(error.localizedDescription))
    }

    private func end(_ run: Run, problem: ListeningProblem?) {
        run.ending = true
        phase = .finishing
        Task {
            if problem == nil { await lastWord(run) }
            // Cancelled meanwhile, and the microphone may belong to the next dictation already.
            guard self.run === run else { return }
            let budget = self.parts.finishBudget
            await Self.within(budget) {
                await run.source.stop()
                await run.pump?.value
            }
            let othersLeft = Task { await run.ownVoice?.finish(within: self.parts.ownVoiceBudget) }
            var last: HeardWords?
            if self.seconds > 0 {
                last = await Self.within(budget) {
                    await run.recognition?.value
                    return try? await run.recognizer.finish()
                } ?? nil
            } else {
                // It heard nothing, and may still be loading its model.
                Task { await run.recognizer.cancel() }
            }
            guard self.run === run else { return }

            // A recognizer that fails at the end still showed its words along the way.
            let all = last.flatMap { $0.text.isEmpty ? nil : $0 } ?? run.heard
            await othersLeft.value
            guard self.run === run else { return }
            let heard = (run.ownVoice?.verdict.words(all) ?? all).text
            run.reader?.cancel()
            guard !heard.isEmpty else {
                self.run = nil
                self.phase = problem.map(Phase.failed) ?? .idle
                self.onFinish?(DictationResult(
                    heard: "", text: "", mode: run.mode, seconds: self.seconds, problem: problem))
                return
            }
            if let ownVoice = run.ownVoice { Task(priority: .utility) { await ownVoice.learn() } }
            let text = await self.parts.clean(heard, run.mode)
            guard self.run === run else { return }
            self.run = nil
            self.phase = .idle
            self.onFinish?(DictationResult(
                heard: heard, text: text, mode: run.mode, seconds: self.seconds, problem: problem))
        }
    }

    /// Waits while the user is still talking. Whoever has stopped before Stop waits for nothing.
    private func lastWord(_ run: Run) async {
        let limit = ContinuousClock.now + parts.tail
        while self.run === run, run.leveler.hearsVoice, ContinuousClock.now < limit {
            try? await Task.sleep(for: .milliseconds(10))
        }
    }

    /// The answer of `work`, or nothing once the budget is spent. A microphone or a recognizer that
    /// hangs keeps hanging on its own, and the dictation goes on without it.
    @discardableResult
    static func within<T: Sendable>(
        _ budget: Duration, _ work: @escaping @MainActor () async -> T
    ) async -> T? {
        let (answers, answer) = AsyncStream<T?>.makeStream(bufferingPolicy: .bufferingOldest(1))
        let worker = Task { answer.yield(await work()) }
        let timer = Task {
            try? await Task.sleep(for: budget)
            answer.yield(nil)
        }
        defer {
            worker.cancel()
            timer.cancel()
        }
        for await first in answers { return first }
        return nil
    }

    private func append(_ newest: [Float]) {
        levels.append(contentsOf: newest)
        if levels.count > Self.levelCount { levels.removeFirst(levels.count - Self.levelCount) }
    }
}
