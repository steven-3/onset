import InflectCore
import SwiftUI

/// Other apps that use Buddy, for pictures and checks. Their calls are made up, and so are the settings they stand in.
extension HelperSample {
    /// The door is open.
    static func guests() -> HelperSample? {
        apart { _ in
            let sample = HelperSample(nil)
            sample.choice.serves = true
            _ = sample.desk.lookAtGuests(program: "/usr/bin/true", on: true, now: sample.now)
            return sample
        }
    }

    static func call(_ number: Int, _ tool: String, _ input: [String: Any], from client: String = "claude-code") -> [String: Any] {
        let input = (try? JSONSerialization.data(withJSONObject: input)).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
        return ["event": "called", "id": number, "call": ["client": client, "session": number, "tool": tool, "input": input]]
    }

    /// What the card shows for this call.
    static func called(_ tool: String, _ input: [String: Any], from client: String = "claude-code", then: (HelperSample) -> Void = { _ in }) -> BarPicture? {
        guard let sample = guests() else { return nil }
        sample.now = AgendaSample.time(0, "9:41")
        sample.send(call(1, tool, input, from: client))
        for reminder in sample.desk.takeCalls(choice: sample.choice, zone: FfiAgendaZone(offsets: [FfiAgendaOffset(since: 0, seconds: 0)], twelveHours: false), now: sample.now) {
            sample.desk.reminderAdded(reminder, id: "made", refused: false, now: sample.now)
        }
        _ = sample.view()
        sample.now += 1000
        then(sample)
        return sample.threadPicture()
    }

    /// The part of the Buddy page, with these of the two on this Mac and connected.
    static func guestsState(on: Bool, connected: [String]) -> HelperState? {
        apart { home in
            for agent in agentFolders { try FileManager.default.createDirectory(at: home.appending(path: agent), withIntermediateDirectories: false) }
            let sample = HelperSample(nil)
            _ = sample.desk.lookAtGuests(program: "/usr/bin/true", on: on, now: sample.now)
            for id in connected { _ = sample.desk.connectGuest(id: id, program: "/usr/bin/true", on: on, now: sample.now) }
            var state = HelperState(view: sample.view())
            let around = FfiConnectionsAround(support: .ready, calendar: nil, reminders: nil, grok: false, grokAnswers: false, grokBot: true)
            state.connections = sample.desk.connections(around: around)
            state.guests = sample.desk.guests(around: around)
            return state
        }
    }
}

extension SnapshotRenderer {
    static let guestBoards: [(String, () -> [BarPicture?])] = [
        ("told", { [
            HelperSample.called("tell_user", ["title": "The build is done", "text": "All 214 tests passed. The new version is ready to try."]),
            HelperSample.called("tell_user", ["title": "The pull request is ready for you", "text": "Two files changed, and one question is left in it.", "link": "https://github.com/example/garden/pull/12"]),
            HelperSample.called("tell_user", ["title": "Migration finished"], from: "codex"),
            HelperSample.called("tell_user", ["title": "The nightly import of all photos from the old library stopped with an error after six hours", "text": "The disk is full. "
                + "I moved nothing and deleted nothing, so you can free some space and start it again whenever you like.", "link": "https://status.a-very-long-company-name.example.com/x"], from: "a-client-with-a-very-long-name-for-itself"),
            HelperSample.called("add_reminder", ["title": "Renew the certificate", "when": "2025-12-24T15:00"]),
        ] }),
        ("asked", { [
            HelperSample.called("ask_user", ["question": "Deploy the new version to production now?", "options": ["Yes, deploy", "Not today"]]),
            HelperSample.called("ask_user", ["question": "What should the new command be called?"], from: "codex"),
            HelperSample.called("ask_user", ["question": "The old test data is 4 GB and nothing reads it any more. What should happen to it before I go on with the import of the new one?",
                                             "options": ["Delete it", "Move it to the archive", "Keep it", "Ask me again tomorrow"]]) {
                let number = $0.desk.threads(now: $0.now).card?.draft?.number ?? 0
                $0.desk.draftWritten(number: number, text: "Keep only the files from this year")
            },
            HelperSample.called("ask_user", ["question": "Deploy the new version to production now?"]) {
                $0.desk.talkStarted(now: $0.now)
                $0.say("Yes, but tell Kim first")
            },
            HelperSample.called("ask_user", ["question": "Which color?"]) {
                let number = $0.desk.threads(now: $0.now).card?.draft?.number ?? 0
                $0.desk.draftWritten(number: number, text: "The dark blue from the logo")
                $0.now += 300_000
                _ = $0.view()
            },
        ] }),
    ]

    /// Everything the app shows about other apps that use Buddy.
    static func guestScenes(to folder: URL, _ store: Store) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let client = store.engine as? MockEngineClient else { return }
        for (name, make) in guestBoards {
            let cards = make()
            for notch in [nil, CGSize(width: 200, height: 38)] as [CGSize?] {
                try writePair(to: folder, name: name + (notch == nil ? "" : "-notch"), size: CGSize(width: 1160, height: 860)) {
                    ZStack {
                        Onset.desktop
                        HStack(alignment: .top, spacing: Space.section) {
                            ForEach(0..<2, id: \.self) { column in
                                VStack(spacing: Space.section) {
                                    ForEach(cards.indices.filter { $0 % 2 == column }, id: \.self) { index in
                                        if let bar = cards[index] { if let notch { bar.around(notch).fixedSize() } else { bar.floating } }
                                    }
                                }
                            }
                        }
                    }.onset(store)
                }
            }
        }
        store.section = .buddy
        for (name, on, connected) in [("page-off", false, []), ("page-on", true, []), ("page-connected", true, ["claude_code", "codex"])] as [(String, Bool, [String])] {
            guard let state = HelperSample.guestsState(on: on, connected: connected) else { continue }
            client.helper = state
            store.update { ($0.helper.talk, $0.helper.serves, $0.helper.servesDay) = (true, on, false) }
            let size = CGSize(width: LayoutSize.window.width, height: 1500)
            try writePair(to: folder, name: name, size: CGSize(width: size.width + Space.section, height: size.height + Space.section)) {
                ZStack { if wallpaper == nil { Onset.desktop }; Workspace().windowProof(size) }.onset(store).environment(\.appearsActive, true)
            }
        }
        client.helper = HelperState()
    }
}
