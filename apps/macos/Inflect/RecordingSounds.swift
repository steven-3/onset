import AudioToolbox
import Foundation

struct RecordingSounds {
    nonisolated enum Cue: String, CaseIterable {
        case start = "RecordingStart"
        case stop = "RecordingStop"
    }

    /// A recording shorter than this is a tap. The first tap of a double-tap is one.
    private static let tap = Duration.milliseconds(350)
    /// A recording that starts this soon after a tap continues it.
    private static let rejoin = Duration.milliseconds(600)

    private enum Phase { case idle, waitingForAudio, recording(since: ContinuousClock.Instant) }
    private var phase = Phase.idle
    private var tapEnded: ContinuousClock.Instant?
    private let now: () -> ContinuousClock.Instant
    private let play: (Cue) -> Void
    var enabled: Bool

    init(enabled: Bool, now: @escaping () -> ContinuousClock.Instant = { .now },
         play: @escaping (Cue) -> Void = Player().play) {
        self.enabled = enabled
        self.now = now
        self.play = play
    }

    mutating func receive(_ event: EngineEvent) {
        switch event {
        case .statusChanged(.recording):
            if case .idle = phase { phase = .waitingForAudio }
        case .audioLevel:
            // The pump sends levels only after the first sample, even on a silent input.
            guard case .waitingForAudio = phase else { break }
            let time = now()
            phase = .recording(since: time)
            // Double-tap to lock is a tap and then a recording. It gets one start and one stop,
            // not start, stop, start on top of each other.
            let continued = tapEnded.map { time - $0 < Self.rejoin } ?? false
            tapEnded = nil
            if enabled && !continued { play(.start) }
        case .statusChanged:
            if case .recording(let since) = phase {
                let time = now()
                if time - since < Self.tap { tapEnded = time }
                else if enabled { play(.stop) }
            }
            // An attempt that heard nothing ends the tap before it.
            if case .waitingForAudio = phase { tapEnded = nil }
            phase = .idle
        default: break
        }
    }

    // Only the serial queue touches the IDs. Registration runs ahead of playback
    // without making the main thread or the capture pump wait for the sound server.
    private nonisolated final class Player: @unchecked Sendable {
        private let queue = DispatchQueue(label: "app.onset.recording-sounds", qos: .userInitiated)
        private var ids: [Cue: SystemSoundID] = [:]

        init() {
            queue.async { [self] in
                for cue in Cue.allCases {
                    var id: SystemSoundID = 0
                    guard let url = Bundle.main.url(forResource: cue.rawValue, withExtension: "wav"),
                          AudioServicesCreateSystemSoundID(url as CFURL, &id) == noErr else {
                        NSLog("Onset could not load %@", cue.rawValue)
                        continue
                    }
                    ids[cue] = id
                }
            }
        }

        func play(_ cue: Cue) {
            queue.async { [self] in
                if let id = ids[cue] { AudioServicesPlaySystemSoundWithCompletion(id, nil) }
            }
        }

        deinit {
            for id in ids.values { AudioServicesDisposeSystemSoundID(id) }
        }
    }
}
