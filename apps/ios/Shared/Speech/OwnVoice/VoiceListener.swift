import Accelerate
import Foundation

/// Hears a dictation beside the recognizer and tells which parts of it somebody other than the user
/// said.
///
/// Somebody across the room or on a television is far softer than the user, who holds the iPhone.
/// But users trail off and lean back, and then they are just as soft. So the voice is compared too:
/// with what is known of the user from earlier dictations, and with the loudest voice in this one.
///
/// A word of the user is never to be lost for this, so every doubt keeps the words:
/// - Until the user has dictated alone twice (`Voiceprints`), all stay.
/// - Whenever the loudest voice is not clearly the known one, nobody can say who is who. All stay.
/// - One voice alone stays, however soft it gets.
/// - Two people about as loud both hold the iPhone, or sit at it. Both stay.
/// - Somebody who talks while the user talks stays. The recognizer follows the louder voice.
/// - A stretch under a second says too little about who it is, and stays.
/// - What sounds a little like the user stays, and so does a whisper, which sounds like nobody.
/// - A stretch that was not decided within a minute, a model that is missing or fails, and whatever
///   is not decided when the time is up: all of it stays.
/// - `VoiceVerdict` keeps the words next to the user's, and those without a time.
actor VoiceListener {
    /// Below this likeness it is somebody else, and from that one on the loudest voice is the user.
    /// A user who laughs was as low as 0.28. With 0.3, 5 to 10 % more of what others say would go.
    private static let other: Float = 0.25, same: Float = 0.35
    /// A whisper has less voice in it, or is brighter.
    private static let voiced: Float = 0.35, bright: Float = -11
    /// All of a dictation is one voice when nothing in it is less alike than this.
    private static let alone: Float = 0.35, aloneWhenSoft: Float = 0.35
    /// What is kept to look at again, in frames: a minute of sound, 2 MB. What was decided about
    /// the time before stays as it is.
    private static let kept = 6_000
    /// How often it looks, and how often it forgets what is older.
    private static let pace = 50, forgets = 500

    /// What the model said about a stretch.
    private struct Heard {
        var place: Range<Int>
        var voices: [Voiceprint]
        var isWhisper: Bool
    }

    private let known: [Voiceprint]
    private let load: @Sendable () -> SpeakerModel?
    private lazy var model = load()
    /// The newest sound and its loudness, in whole frames, and the number of the first of them.
    private var sound: [Int16] = []
    private var power: [Float] = []
    private var first = 0
    /// Less than a frame.
    private var rest: [Float] = []
    /// What was decided about the frames before `first`.
    private var past = VoiceVerdict()
    private var heard: [Heard] = []
    private var looked = 0

    init(known: [Voiceprint], load: @escaping @Sendable () -> SpeakerModel?) {
        (self.known, self.load) = (known, load)
    }

    private var end: Int { first + power.count }

    /// Takes in what comes next. The answer is there when it was time to look.
    func hear(_ samples: Samples) -> VoiceVerdict? {
        rest += samples
        let whole = rest.count - rest.count % VoiceScan.frame
        power += VoiceSound.frames(rest[..<whole])
        sound += rest[..<whole].lazy.map { Int16(max(-1, min(1, $0)) * 32_767) }
        rest.removeFirst(whole)
        guard end - looked >= Self.pace else { return nil }
        looked = end
        let verdict = look(until: nil)
        if power.count >= Self.kept + Self.forgets { forget(verdict) }
        return verdict
    }

    /// The last look. What is not decided by then stays.
    func finish(by time: ContinuousClock.Instant) -> VoiceVerdict { look(until: time) }

    private func forget(_ verdict: VoiceVerdict) {
        let gone = power.count - Self.kept
        power.removeFirst(gone)
        sound.removeFirst(gone * VoiceScan.frame)
        first += gone
        past = verdict.until(first)
        heard.removeAll { $0.place.lowerBound < first }
    }

    private func look(until time: ContinuousClock.Instant?) -> VoiceVerdict {
        guard let scan = VoiceScan(power: power) else { return past.followed(by: power.count) }
        var verdict = past.followed(user: scan.near, talks: scan.talks)
        let soft = scan.stretches.filter {
            VoiceScan.loudHalf(power[$0]) <= scan.loudest * VoiceScan.power(-VoiceScan.far)
        }
        guard known.count >= Voiceprints.enough, !soft.isEmpty,
              let user = user(in: scan), isKnown(user) else { return verdict }
        var others: [Range<Int>] = []
        // The newest first: the others were heard before, most of the time.
        for stretch in soft.reversed() {
            if let time, .now >= time { break }
            guard let heard = hear(stretch), !heard.isWhisper else { continue }
            let likeness = heard.voices.map { voice in
                (known + user).map { SpeakerModel.likeness($0, voice) }.max() ?? 1
            }
            if let most = likeness.max(), most < Self.other { others.append(heard.place) }
        }
        verdict.others += others.reversed()
        verdict.othersTalkNow = others.first.map { end - $0.upperBound < 30 } ?? false
        return verdict
    }

    /// The newest sound of the loudest voice.
    private func user(in scan: VoiceScan) -> [Voiceprint]? {
        let window = SpeakerModel.window / VoiceScan.frame
        let frames = Array(scan.nearFrames.suffix(3 * window))
        return frames.count >= window / 2 ? voices(in: frames) : nil
    }

    private func isKnown(_ voices: [Voiceprint]) -> Bool {
        voices.allSatisfy { voice in known.contains { SpeakerModel.likeness($0, voice) >= Self.same } }
    }

    /// `stretch` counts from the first frame that is kept.
    private func hear(_ stretch: Range<Int>) -> Heard? {
        let place = stretch.lowerBound + first..<stretch.upperBound + first
        // The edges move a little as the dictation goes on.
        if let before = heard.last(where: {
            abs($0.place.lowerBound - place.lowerBound) <= 10 && abs($0.place.upperBound - place.upperBound) <= 10
        }) { return before }
        guard let voices = voices(in: Array(stretch), every: SpeakerModel.window / VoiceScan.frame / 2) else { return nil }
        let sound = sound[stretch.lowerBound * VoiceScan.frame..<stretch.upperBound * VoiceScan.frame].map { Float($0) / 32_767 }
        let isWhisper = VoiceSound.voicedShare(sound) < Self.voiced || VoiceSound.brightness(sound) >= Self.bright
        heard.removeAll { $0.place.lowerBound == place.lowerBound }
        heard.append(Heard(place: place, voices: voices, isWhisper: isWhisper))
        return heard.last
    }

    /// The voices in these frames, 2 s each, spread over all of them, ten at the most. Fewer frames
    /// are repeated.
    private func voices(in frames: [Int], every step: Int = SpeakerModel.window / VoiceScan.frame) -> [Voiceprint]? {
        let window = SpeakerModel.window / VoiceScan.frame
        let count = min(10, 1 + (max(0, frames.count - window) + step - 1) / step)
        var found: [Voiceprint] = []
        for index in 0..<count {
            let start = count == 1 ? 0 : (frames.count - window) * index / (count - 1)
            guard let voice = model?.voice({ [sound] to in
                for place in 0..<window {
                    let from = frames[(start + place) % frames.count] * VoiceScan.frame
                    for offset in 0..<VoiceScan.frame {
                        to[place * VoiceScan.frame + offset] = Float(sound[from + offset]) / 32_767
                    }
                }
            }) else { return nil }
            found.append(voice)
        }
        return found
    }

    /// The voice of this dictation when one person said all of it, for `Voiceprints`.
    func onlyVoice() -> Voiceprint? {
        guard past.others.isEmpty, let scan = VoiceScan(power: power) else { return nil }
        let frames = scan.nearFrames
        guard frames.count >= 300, let voices = voices(in: frames) else { return nil }
        for (index, one) in voices.enumerated() {
            guard voices[..<index].allSatisfy({ SpeakerModel.likeness($0, one) >= Self.alone }) else { return nil }
        }
        for stretch in scan.stretches {
            guard let heard = hear(stretch), heard.voices.allSatisfy({ voice in
                voices.contains { SpeakerModel.likeness($0, voice) >= Self.aloneWhenSoft }
            }) else { return nil }
        }
        let sum = voices.dropFirst().reduce(voices[0]) { vDSP.add($0, $1) }
        let length = vDSP.sumOfSquares(sum).squareRoot()
        return length > 0 ? vDSP.divide(sum, length) : nil
    }
}
