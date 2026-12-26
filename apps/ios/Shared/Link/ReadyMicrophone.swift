import Foundation

/// The app's microphone, which can stay open between dictations. iOS does not let an app in the
/// background open one, so a microphone that is open already is what makes the app useful to the
/// keyboard. Sound recorded between dictations is dropped here and reaches nobody.
///
/// A busy phone reads sound later than it was recorded, so who may hear a piece is settled by its
/// place in the stream: a dictation puts a mark behind all sound recorded before it, and hears only
/// what comes after the mark.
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
    /// The last one made: opening, open or closed.
    private weak var latest: Open?

    private final class Open {
        let source: any AudioSource
        var pump: Task<Void, Never>?
        /// Who hears the sound that is read now.
        weak var hearing: Turn?
        /// What to do at each mark still in the stream, the first one first.
        private var marks: [() -> Void] = []

        init(_ source: any AudioSource) { self.source = source }

        /// Runs `reached` once all sound recorded until now has been read. At once if there is none.
        func mark(_ reached: @escaping () -> Void) {
            if source.mark() { marks.append(reached) } else { reached() }
        }

        func read(_ samples: Samples) {
            if !samples.isEmpty { hearing?.hear(samples) } else if !marks.isEmpty { marks.removeFirst()() }
        }
    }

    init(tail: Duration, _ make: @escaping () -> any AudioSource) { (self.tail, self.make) = (tail, make) }

    var isReady: Bool { readyUntil != nil }

    /// The microphone for one dictation, which hears what is recorded from this moment on.
    func forOneDictation() -> any AudioSource {
        let next = Turn(self)
        hand(to: next)
        return next
    }

    private func hand(to next: Turn) {
        guard let latest, next.asked !== latest else { return }
        next.asked = latest
        latest.mark { [weak latest, weak next] in
            latest?.hearing?.hearsNoMore()
            latest?.hearing = next
        }
    }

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
            latest = opened
            opened.hearing = turn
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
                for try await samples in sound { opened.read(samples) }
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
        /// Holds what is heard before `start`.
        private let stream: AsyncThrowingStream<Samples, any Error>
        private let sound: AsyncThrowingStream<Samples, any Error>.Continuation
        private var heardSound = false
        private var tail: AsyncStream<Int>.Continuation?
        /// All sound from before Stop has been read, and the last words begin.
        private var isTail = false
        private var isOver = false
        private var isStopped = false
        /// The microphone this one has its mark in.
        weak var asked: Open?

        init(_ microphone: ReadyMicrophone) {
            self.microphone = microphone
            (stream, sound) = AsyncThrowingStream<Samples, any Error>.makeStream()
        }

        func start() async throws -> AsyncThrowingStream<Samples, any Error> {
            guard let microphone else { throw ListeningProblem.interrupted }
            microphone.deadline?.cancel()
            if microphone.readyUntil != nil {
                microphone.readyUntil = nil
                microphone.onChange?()
            }
            microphone.turn = self
            microphone.hand(to: self)
            _ = try await microphone.opened()
            return stream
        }

        func hear(_ samples: Samples) {
            if !heardSound { heardSound = samples.contains { $0 != 0 } }
            sound.yield(samples)
            if isTail { tail?.yield(samples.count) }
        }

        /// The sound from here on is for another dictation.
        func hearsNoMore() {
            isOver = true
            tail?.finish()
            if isStopped { sound.finish() }
        }

        func end(_ error: (any Error)?) {
            sound.finish(throwing: error)
            tail?.finish()
        }

        func stop() async {
            guard let microphone else { return }
            // Another dictation has the microphone already. What this one said is read up to there.
            guard microphone.turn === self else {
                isStopped = true
                if isOver { sound.finish() }
                return
            }
            // Still opening. Whoever started it stops it again once it is open.
            guard microphone.open != nil else { return }
            self.microphone = nil
            await lastWords(microphone)
            defer { sound.finish() }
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
        private func lastWords(_ microphone: ReadyMicrophone) async {
            guard !isOver else { return }
            let (next, tail) = AsyncStream<Int>.makeStream()
            self.tail = tail
            // Only here is it known whether the microphone gave anything but zeros.
            microphone.open?.mark { [weak self] in
                if self?.heardSound == true { self?.isTail = true } else { tail.finish() }
            }
            let time = microphone.tail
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
