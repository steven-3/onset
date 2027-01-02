import Foundation

/// "Write only my voice", for one dictation: hears the sound beside the recognizer, in the
/// background, and takes the words of other people out of what was heard.
final class OwnVoice {
    private(set) var verdict = VoiceVerdict()
    /// Another part is somebody else's, or the user's after all.
    var onChange: (() -> Void)?

    private let listener: VoiceListener
    private let prints: Voiceprints
    private let isWanted: () -> Bool
    private let sound: AsyncStream<Samples>.Continuation
    private var isNews = false
    private var reader: Task<Void, Never>?

    init(
        prints: Voiceprints = Voiceprints(), isWanted: @escaping () -> Bool = { true },
        model: @escaping @Sendable () -> SpeakerModel? = { SpeakerModel.bundled() }
    ) {
        (self.prints, self.isWanted) = (prints, isWanted)
        let listener = VoiceListener(known: prints.load(), load: model)
        self.listener = listener
        let (stream, sound) = AsyncStream<Samples>.makeStream()
        self.sound = sound
        reader = Task(priority: .utility) { [weak self] in
            for await samples in stream {
                guard let next = await listener.hear(samples) else { continue }
                self?.take(next)
            }
        }
    }

    deinit { reader?.cancel() }

    /// The sound as the microphone heard it, before `Leveler`.
    func hear(_ samples: Samples) { sound.yield(samples) }

    /// Whether somebody else was found to be talking, once for each time it was looked at. The user
    /// may have begun to talk since.
    func othersBegan() -> Bool {
        defer { isNews = false }
        return isNews && verdict.othersTalkNow
    }

    /// No more sound comes. Decides what is open still, in the time that is left for it.
    func finish(within budget: Duration) async {
        sound.finish()
        let end = ContinuousClock.now + budget
        let (listener, reader) = (listener, reader)
        let last = await DictationSession.within(budget) {
            await reader?.value
            return await listener.finish(by: end)
        }
        if let last { take(last) }
    }

    /// Learns how the user sounds, when nobody else was heard. After the text is out: it takes a moment.
    func learn() async {
        guard isWanted(), let voice = await listener.onlyVoice(), isWanted() else { return }
        prints.add(voice)
    }

    private func take(_ next: VoiceVerdict) {
        let isNew = next.others != verdict.others
        (verdict, isNews) = (next, true)
        if isNew { onChange?() }
    }
}
