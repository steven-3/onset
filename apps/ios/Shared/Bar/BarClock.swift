import Foundation

/// Time for the bar. The tests bring their own.
protocol BarClock: AnyObject {
    var now: TimeInterval { get }
    /// Calls `action` once, at `time`. Replaces the call asked for before.
    func wake(at time: TimeInterval?, _ action: @escaping () -> Void)
}

final class SystemClock: BarClock {
    private var sleeper: Task<Void, Never>?
    var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    func wake(at time: TimeInterval?, _ action: @escaping () -> Void) {
        sleeper?.cancel()
        sleeper = time.map { time in
            Task {
                try? await Task.sleep(for: .seconds(max(0, time - now)))
                if !Task.isCancelled { action() }
            }
        }
    }
}

/// The moments the bar waits for. Each kind is due at most once.
struct Alarms {
    enum Kind: Hashable, CaseIterable {
        /// The finger stayed long enough to be holding.
        case hold
        case slowStart, giveUpStarting
        case noWords, silence, longest
        /// Once in a while during a dictation: is the microphone still there, how long is it.
        case pulse
        /// The newest words are not saved yet.
        case draft
        case rewriting, rewriterBudget
        /// The last words did not come. The ones already shown are used.
        case result
        case write
        case confirmation, stepBack
        case notice, appOpens
        /// The field was emptied, or our words are gone from it. Once more, to be sure.
        case emptied, moved
        case typing
    }

    private var due: [Kind: TimeInterval] = [:]
    var next: TimeInterval? { due.values.min() }

    subscript(kind: Kind) -> TimeInterval? {
        get { due[kind] }
        set { due[kind] = newValue }
    }
    mutating func clear(_ kinds: Kind...) { for kind in kinds { due[kind] = nil } }
    mutating func clear(allBut kept: Kind...) { due = due.filter { kept.contains($0.key) } }

    /// The next one whose time has come, taken off the list.
    mutating func ring(at now: TimeInterval) -> Kind? {
        guard let first = due.min(by: { $0.value < $1.value }), first.value <= now else { return nil }
        due[first.key] = nil
        return first.key
    }
}
