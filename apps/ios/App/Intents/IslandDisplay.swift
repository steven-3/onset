import ActivityKit
import Foundation

/// Shows a dictation as a Live Activity. Keeps only its id: ActivityKit does not let an activity
/// travel between actors.
final class IslandDisplay: GlanceDisplay {
    private var id: String?

    init() {
        // An activity of an app process that iOS ended still says "Listening…".
        for old in Activity<DictationActivity>.activities.map(\.id) {
            Task { await Self.end(old) }
        }
    }

    var isAllowed: Bool { ActivityAuthorizationInfo().areActivitiesEnabled }

    var isShowing: Bool {
        switch id.flatMap(Self.activity)?.activityState {
        case .active, .stale, .pending: true
        default: false
        }
    }

    func show(_ glance: Glance) throws {
        let words = DictationActivity.Said(
            listening: said.listening, rewriting: said.rewriting, copiedToClipboard: said.copiedToClipboard,
            copied: said.copied, copy: said.copy)
        id = try Activity.request(attributes: DictationActivity(said: words), content: Self.content(glance)).id
    }

    func update(_ glance: Glance, announces: Bool) async {
        guard let id else { return }
        await Self.update(id, Self.content(glance), announces ? Self.alert(glance) : nil)
    }

    func remove() async {
        guard let last = id else { return }
        id = nil
        await Self.end(last)
    }

    nonisolated private static func activity(_ id: String) -> Activity<DictationActivity>? {
        Activity<DictationActivity>.activities.first { $0.id == id }
    }

    @concurrent private static func update(
        _ id: String, _ content: ActivityContent<Glance>, _ alert: AlertConfiguration?
    ) async {
        await activity(id)?.update(content, alertConfiguration: alert)
    }

    @concurrent private static func end(_ id: String) async {
        await activity(id)?.end(nil, dismissalPolicy: .immediate)
    }

    /// Opens the Island for a moment. The sound is a silent file: it should not ring.
    private static func alert(_ glance: Glance) -> AlertConfiguration {
        let isCopied = glance.stage == .copied
        return AlertConfiguration(
            title: "\(isCopied ? said.copiedToClipboard : OutsideWords.textReady)",
            body: "\(isCopied ? OutsideWords.howToPaste : OutsideWords.tapToCopy)",
            sound: .named("quiet.caf"))
    }

    private static func content(_ glance: Glance) -> ActivityContent<Glance> {
        ActivityContent(
            state: glance,
            staleDate: glance.isOver ? nil : Date(timeIntervalSinceNow: GlanceFeed.staysCurrent * 2))
    }
}
