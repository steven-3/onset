import InflectCore
import SwiftUI

/// What the user clicked about a thread of T3 Code. `Desk` in blood/engine/helper/threads.blood has the rules.
nonisolated enum ThreadRequest: Codable, Equatable {
    /// One of the rows of a card with `picks`.
    case pick(String)
    /// Send on a draft: its number, and the text as it stands in the field.
    case send(UInt64, String)
    case cancel
    /// Answer on a thread that waits.
    case answer(String)
    /// T3 Code asks in the browser.
    case allowWriting(String)
}

extension HelperAgent {
    func thread(_ request: ThreadRequest) {
        switch request {
        case .pick(let id): _ = desk.pickThread(id: id, now: Self.now)
        case .send(let number, let text): _ = desk.sendDraft(number: number, text: text, now: Self.now)
        case .cancel: desk.cancelDraft()
        case .answer(let id): _ = desk.answerThread(id: id, now: Self.now)
        case .allowWriting(let server): desk.allowWriting(server: server)
        }
        refresh()
    }
}

/// Under the alerts of T3 Code in Settings: whether Buddy reads threads for a summary, and whether it writes to them.
struct ThreadSettings: View {
    @Environment(Store.self) private var store

    var body: some View {
        SettingToggle("helper.read_threads", store.binding(\.helper.readThreads))
        Rule()
        SettingToggle("helper.write_threads", store.binding(\.helper.writeThreads))
        ForEach(store.helper.threads?.writing ?? [], id: \.server) { machine in
            Rule()
            SettingRow(machine.name, help: machine.line) {
                if !machine.button.isEmpty {
                    Button(machine.button) { store.askHelper(.thread(.allowWriting(machine.server))) }
                        .accessibilityLabel("\(machine.button) \(machine.name)")
                }
            }
        }
    }
}
