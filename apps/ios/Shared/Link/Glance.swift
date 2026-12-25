import Foundation

/// What the Island and the Lock Screen show of a dictation. iOS allows 4 KB of it.
nonisolated struct Glance: Codable, Hashable, Sendable {
    enum Stage: String, Codable, Sendable {
        case starting, listening, finishing
        case copied
        /// iOS refused the clipboard. A tap opens Onset, which may use it.
        case copyFailed
        case nothingHeard
        /// It never began, or broke before a word was heard.
        case failed
    }

    var stage: Stage
    var words = ""
    /// When the microphone opened, for the timer.
    var since: Date

    var isOver: Bool {
        switch stage {
        case .starting, .listening, .finishing: false
        case .copied, .copyFailed, .nothingHeard, .failed: true
        }
    }

    /// The end of a long text. Its beginning moves only every hundred characters or so, so the
    /// lines on screen do not break anew with every word.
    static func tail(of text: String) -> String {
        let step = 100, kept = 160
        guard text.count > kept + step else { return text }
        let dropped = (text.count - kept) / step * step
        let rest = text.dropFirst(dropped)
        guard let space = rest.firstIndex(where: \.isWhitespace) else { return String(rest) }
        return String(rest[rest.index(after: space)...])
    }
}

/// The Live Activity, or a stand-in for it.
protocol GlanceDisplay: AnyObject {
    /// Off in Settings, or not on this device. iOS ends a recording that began in the background
    /// without a Live Activity.
    var isAllowed: Bool { get }
    /// Still there. The user can swipe it away.
    var isShowing: Bool { get }
    func show(_ glance: Glance) throws
    /// `announces`: the Island opens for a moment.
    func update(_ glance: Glance, announces: Bool) async
    func remove() async
}

/// Decides what is worth an update: a new stage at once, new words at most once a second.
final class GlanceFeed {
    private let display: any GlanceDisplay
    private let wordsEvery: Double
    private var shown: Glance?
    private var updatedAt = 0.0
    private var queue: Task<Void, Never>?

    /// iOS marks what is older than twice this as out of date, so a killed app does not seem to
    /// listen for hours.
    static let staysCurrent = 10.0

    init(_ display: any GlanceDisplay, wordsEvery: Double = 1) {
        (self.display, self.wordsEvery) = (display, wordsEvery)
    }

    var isAllowed: Bool { display.isAllowed }
    var isShowing: Bool { shown != nil }

    func begin(_ glance: Glance) throws {
        // Also the last one's when it is over but not taken away yet.
        if display.isShowing {
            enqueue { [display] in await display.update(glance, announces: false) }
        } else {
            try display.show(glance)
        }
        (shown, updatedAt) = (glance, LinkClock.now)
    }

    func update(_ glance: Glance) {
        guard let shown else { return }
        let age = LinkClock.age(of: updatedAt)
        let isDue = glance.stage != shown.stage
            || (glance != shown && age >= wordsEvery)
            || age >= Self.staysCurrent
        guard isDue else { return }
        (self.shown, updatedAt) = (glance, LinkClock.now)
        enqueue { [display] in await display.update(glance, announces: glance.stage == .copied || glance.stage == .copyFailed) }
    }

    /// Takes it away after `time`, unless a new dictation shows itself before that.
    func end(after time: Duration) -> Task<Void, Never> {
        let last = shown
        return Task {
            try? await Task.sleep(for: time)
            guard let last, shown == last else { return }
            shown = nil
            enqueue { [self] in
                // A new dictation took it over in the meantime.
                if shown == nil { await display.remove() }
            }
            await queue?.value
        }
    }

    /// Updates arrive in the order they were made.
    private func enqueue(_ work: @escaping () async -> Void) {
        queue = Task { [queue] in
            await queue?.value
            await work()
        }
    }
}
