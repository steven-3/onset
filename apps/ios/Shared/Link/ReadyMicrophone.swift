import Foundation

/// The app's microphone, which can stay open between dictations. iOS does not let an app in the
/// background open one, so a microphone that is open already is what makes the app useful to the
/// keyboard. Sound that arrives between dictations is dropped here and reaches nobody.
final class ReadyMicrophone {
    /// The samples in one piece of sound, which is half of what iOS hands over at a time.
    nonisolated static let piece = 800

    /// While merely ready: when the microphone closes by itself.
    private(set) var readyUntil: Date?
    var onChange: (() -> Void)?
    /// How long to stay open after the dictation that ends now. Nothing: not at all.
    var stay: () -> Duration? = { nil }

    private let make: () -> any AudioSource
    private let tail: Duration
    private var open: Open?
    private var opening: Task<Open, any Error>?
    private var closing: Task<Void, Never>?
    private var deadline: Task<Void, Never>?
    private weak var turn: Turn?

    private final class Open {
        let source: any AudioSource
        var pump: Task<Void, Never>?
        init(_ source: any AudioSource) { self.source = source }
    }

    init(tail: Duration, _ make: @escaping () -> any AudioSource) { (self.tail, self.make) = (tail, make) }

    var isReady: Bool { readyUntil != nil }

    /// The microphone for one dictation.
    func forOneDictation() -> any AudioSource { Turn(self) }

    /// Opens the microphone, or keeps it open, for `time` from now. Only works in the foreground.
    func stayReady(for time: Duration) async throws {
        if open == nil { _ = try await opened() }
        guard turn == nil else { return }
        wait(time)
    }

    /// Closes the microphone now, unless a dictation is using it.
    func stopStayingReady() {
        guard isReady else { return }
        Task { if isReady { await close() } }
    }

    /// Another time from now on. Nothing changes for a closed microphone or during a dictation.
    func change(to time: Duration?) {
        guard isReady else { return }
        if let time, time > .zero { wait(time) } else { stopStayingReady() }
    }

    private func wait(_ time: Duration) {
        deadline?.cancel()
        readyUntil = Date(timeIntervalSinceNow: time / .seconds(1))
        deadline = Task { [weak self] in
            try? await Task.sleep(for: time)
            guard !Task.isCancelled else { return }
            await self?.close()
        }
        onChange?()
    }

    private func opened() async throws -> Open {
        if let open { return open }
        if let opening { return try await opening.value }
        let task = Task { [closing] in
            await closing?.value
            let opened = Open(make())
            let sound = try await opened.source.start()
            opened.pump = pump(sound, from: opened)
            open = opened
            return opened
        }
        opening = task
        defer { opening = nil }
        return try await task.value
    }

    private func pump(
        _ sound: AsyncThrowingStream<Samples, any Error>, from opened: Open
    ) -> Task<Void, Never> {
        Task { [weak self] in
            do {
                for try await samples in sound { self?.turn?.hear(samples) }
                self?.ended(opened, nil)
            } catch {
                self?.ended(opened, error)
            }
        }
    }

    /// iOS closed the microphone, for a call or another app.
    private func ended(_ ended: Open, _ error: (any Error)?) {
        guard open === ended else { return }
        open = nil
        turn?.end(error)
        noLongerReady()
    }

    private func close() async {
        guard let last = open else { return }
        open = nil
        noLongerReady()
        let closing = Task {
            await last.source.stop()
            await last.pump?.value
        }
        self.closing = closing
        await closing.value
    }

    private func noLongerReady() {
        deadline?.cancel()
        guard readyUntil != nil else { return }
        readyUntil = nil
        onChange?()
    }

    /// One dictation's share of the microphone. Ending it ends nothing but itself.
    private final class Turn: AudioSource {
        private var microphone: ReadyMicrophone?
        private var sound: AsyncThrowingStream<Samples, any Error>.Continuation?
        private var heardSound = false
        private var tail: AsyncStream<Int>.Continuation?

        init(_ microphone: ReadyMicrophone) { self.microphone = microphone }

        func start() async throws -> AsyncThrowingStream<Samples, any Error> {
            guard let microphone else { throw ListeningProblem.interrupted }
            microphone.deadline?.cancel()
            if microphone.readyUntil != nil {
                microphone.readyUntil = nil
                microphone.onChange?()
            }
            let (stream, sound) = AsyncThrowingStream<Samples, any Error>.makeStream()
            self.sound = sound
            microphone.turn = self
            _ = try await microphone.opened()
            return stream
        }

        func hear(_ samples: Samples) {
            if !heardSound { heardSound = samples.contains { $0 != 0 } }
            sound?.yield(samples)
            tail?.yield(samples.count)
        }

        func end(_ error: (any Error)?) {
            sound?.finish(throwing: error)
            tail?.finish()
        }

        func stop() async {
            // Still opening. Whoever started it stops it again once it is open.
            guard let microphone, microphone.turn === self, microphone.open != nil else { return }
            self.microphone = nil
            if heardSound { await lastWords(microphone.tail) }
            defer { sound?.finish() }
            // Another dictation did not wait for this one to end, and has the microphone.
            guard microphone.turn === self else { return }
            // A microphone that only ever gave zeros is not worth keeping.
            if heardSound, microphone.open != nil, let time = microphone.stay(), time > .zero {
                microphone.turn = nil
                microphone.wait(time)
            } else {
                await microphone.close()
                if microphone.turn === self { microphone.turn = nil }
            }
        }

        /// What was said just before Stop is still on its way, in both halves of what iOS brings next.
        private func lastWords(_ time: Duration) async {
            let (next, tail) = AsyncStream<Int>.makeStream()
            self.tail = tail
            let limit = Task {
                try? await Task.sleep(for: time)
                tail.finish()
            }
            var heard = 0
            for await count in next {
                heard += count
                if heard > ReadyMicrophone.piece { break }
            }
            limit.cancel()
            self.tail = nil
        }
    }
}
