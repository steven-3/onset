import Foundation
import Synchronization

/// Writes a beat at a steady pace from its own queue, so a busy main thread does not look like a
/// dead process. Letting go of it without `stop` leaves the last beat to grow old, as a kill does.
nonisolated final class Pulse: Sendable {
    private let folder: LinkFolder
    private let file: LinkFolder.File
    private let beat: Mutex<Beat>
    private let timer: Mutex<(source: any DispatchSourceTimer, interval: Double)?>
    private let queue = DispatchQueue(label: "app.onset.dictation.pulse", qos: .userInitiated)

    init(folder: LinkFolder, file: LinkFolder.File, launch: UUID) {
        (self.folder, self.file) = (folder, file)
        beat = Mutex(Beat(launch: launch, at: 0))
        timer = Mutex(nil)
    }

    deinit { timer.withLock { $0?.source.cancel() } }

    /// What the next beats say.
    func say(_ change: (inout Beat) -> Void) { beat.withLock { change(&$0) } }

    /// Beats now, and from now on.
    func run(every interval: Double) {
        queue.sync { write() }
        timer.withLock { timer in
            guard timer?.interval != interval else { return }
            timer?.source.cancel()
            let source = DispatchSource.makeTimerSource(queue: queue)
            source.schedule(deadline: .now() + interval, repeating: interval, leeway: .milliseconds(10))
            source.setEventHandler { [weak self] in self?.write() }
            source.resume()
            timer = (source, interval)
        }
    }

    /// The process lives on and has nothing to offer.
    func stop() {
        timer.withLock {
            $0?.source.cancel()
            $0 = nil
        }
        // After a beat that is being written right now.
        queue.sync { folder.remove(file) }
    }

    private func write() {
        let now = beat.withLock { beat in
            beat.at = LinkClock.now
            return beat
        }
        try? folder.write(now, to: file)
    }
}
