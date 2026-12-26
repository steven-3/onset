#if os(iOS)
import AVFoundation
import Synchronization

/// The microphone of the Onset app. It mixes with other apps' sound and carries on in the
/// background, which the keyboard relies on when it cannot record by itself.
final class AppMicrophone: AudioSource {
    private let outlet = Outlet()
    private var engine: AVAudioEngine?
    private var opening: Task<Void, any Error>?
    private var observers: [any NSObjectProtocol] = []
    /// Counts starts and stops, so that a start that took long knows whether it still matters.
    private var turn = 0

    func start() async throws -> AsyncThrowingStream<Samples, any Error> {
        turn += 1
        let mine = turn
        guard await AVAudioApplication.requestRecordPermission() else {
            throw ListeningProblem.microphoneDenied
        }
        guard turn == mine else { throw CancellationError() }
        let (stream, sound) = AsyncThrowingStream<Samples, any Error>.makeStream()
        outlet.connect(sound)
        do {
            try await open()
        } catch {
            if turn == mine { outlet.disconnect() }
            throw Self.problem(error)
        }
        guard turn == mine else { throw CancellationError() }
        return stream
    }

    func stop() async {
        turn += 1
        outlet.disconnect()
        close()
    }

    func mark() -> Bool { outlet.mark() }

    private func open() async throws {
        guard engine?.isRunning != true else { return }
        if opening == nil {
            opening = Task {
                defer { opening = nil }
                close()
                let engine = try await Self.open(outlet)
                self.engine = engine
                observe(engine)
                // Everybody who wanted it stopped while it was opening.
                if outlet.isIdle { close() }
                if self.engine?.isRunning == false { reconnect() }
            }
        }
        try await opening?.value
    }

    private func close() {
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        if let engine { Self.shut(engine) }
        engine = nil
    }

    private func interrupt() {
        close()
        outlet.disconnect(throwing: ListeningProblem.interrupted)
    }

    private func observe(_ engine: AVAudioEngine) {
        let center = NotificationCenter.default
        observers.forEach(center.removeObserver)
        observers = [
            // A call, Siri or an alarm.
            center.addObserver(
                forName: AVAudioSession.interruptionNotification, object: nil, queue: .main
            ) { [weak self] note in
                let kind = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
                guard kind == AVAudioSession.InterruptionType.began.rawValue else { return }
                MainActor.assumeIsolated { self?.interrupt() }
            },
            center.addObserver(
                forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.interrupt() }
            },
            // A headset came or went, and the engine has stopped.
            center.addObserver(
                forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.reconnect() }
            },
        ]
    }

    /// Goes on with the new microphone, in a new engine: the old one may keep the old format, and a
    /// tap whose format is not the microphone's ends the app. The session stays active, because an
    /// app in the background could not activate it again.
    private func reconnect() {
        guard let old = engine else { return }
        // Not in here: letting go of an engine inside its own notification can hang.
        Task {
            guard engine === old else { return }
            Self.silence(old)
            let new = AVAudioEngine()
            engine = new
            do {
                try Self.listen(new, outlet)
                observe(new)
                // The microphone changed again before anybody was told.
                if !new.isRunning { reconnect() }
            } catch {
                interrupt()
            }
        }
    }

    private static func problem(_ error: any Error) -> any Error {
        if error is ListeningProblem || error is CancellationError { return error }
        // A phone call holds the microphone.
        let code = AVAudioSession.ErrorCode(rawValue: (error as NSError).code)
        if code == .insufficientPriority || code == .isBusy { return ListeningProblem.interrupted }
        return ListeningProblem.failed(error.localizedDescription)
    }

    /// Opening takes a few hundred milliseconds, so it happens off the main thread.
    @concurrent
    private nonisolated static func open(_ outlet: Outlet) async throws -> sending AVAudioEngine {
        let session = AVAudioSession.sharedInstance()
        // Without this iOS mutes the taps in the hand while the microphone is open.
        try? session.setAllowHapticsAndSystemSoundsDuringRecording(true)
        // The iPhone's own microphone, also with a Bluetooth headset: the phone is in the hand, and
        // changing a headset to its call profile costs the first words and spoils the music.
        // Without the speaker option other apps' music moves to the earpiece.
        // The default mode, for the sake of a quiet voice: Apple says of the measurement mode, and
        // of the chat modes without voice processing, that they turn off dynamics processing of the
        // input. Voice processing would turn down other apps' sound and may take a quiet voice for
        // noise.
        try session.setCategory(.playAndRecord, mode: .default, options: [
            .mixWithOthers, .defaultToSpeaker, .allowBluetoothA2DP,
        ])
        try session.setActive(true)
        let engine = AVAudioEngine()
        do {
            try listen(engine, outlet)
        } catch {
            shut(engine)
            throw error
        }
        return engine
    }

    private nonisolated static func listen(_ engine: AVAudioEngine, _ outlet: Outlet) throws {
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0,
              let converter = SoundConverter(from: format, to: .samples) else {
            throw ListeningProblem.interrupted
        }
        input.installTap(
            onBus: 0, bufferSize: AVAudioFrameCount(format.sampleRate / 20), format: format
        ) { buffer, _ in
            if let piece = converter.convert(buffer) { outlet.send(piece.samples) }
        }
        engine.prepare()
        try engine.start()
    }

    private nonisolated static func silence(_ engine: AVAudioEngine) {
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
    }

    private nonisolated static func shut(_ engine: AVAudioEngine) {
        silence(engine)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
}

/// Where the audio thread puts the sound: the running dictation, or nowhere.
private nonisolated final class Outlet: Sendable {
    typealias Sound = AsyncThrowingStream<Samples, any Error>.Continuation
    private let sound = Mutex<Sound?>(nil)

    var isIdle: Bool { sound.withLock { $0 == nil } }

    func connect(_ next: Sound) {
        disconnect()
        sound.withLock { $0 = next }
    }

    func disconnect(throwing problem: (any Error)? = nil) {
        let last = sound.withLock { sound in
            defer { sound = nil }
            return sound
        }
        last?.finish(throwing: problem)
    }

    /// Between two calls of `send`, so what the audio thread brings later stands behind it.
    func mark() -> Bool { sound.withLock { $0?.mark() == true } }

    /// iOS hands over a tenth of a second at a time. Half of that keeps the waveform moving.
    func send(_ samples: Samples) {
        sound.withLock { sound in
            guard let sound else { return }
            for start in stride(from: 0, to: samples.count, by: ReadyMicrophone.piece) {
                sound.yield(Samples(samples[start..<min(start + ReadyMicrophone.piece, samples.count)]))
            }
        }
    }
}
#endif
