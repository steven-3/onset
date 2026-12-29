import InflectCore
import SwiftUI

// Other apps on this Mac that use Buddy (MCP). blood/engine/helper/guests.blood decides what they may do, and
// blood/engine/agents/servers.blood writes into the settings of Claude Code and Codex.

/// The switch for all of them, and a row each for the two that Onset can set up itself.
struct GuestsGroup: View {
    @Environment(Store.self) private var store
    @State private var copied = false

    private var on: Bool { store.settings.helper.serves }

    var body: some View {
        CardGroup("Other apps") {
            SettingToggle("helper.serves", store.binding(\.helper.serves)).disabled(store.helper.support != .ready)
            Rule()
            SettingToggle("helper.serves_day", store.binding(\.helper.servesDay)).disabled(!on)
            // One that is not on this Mac has nothing to connect.
            ForEach((store.helper.guests?.rows ?? []).filter { $0.state != .notInstalled }) { item in
                Rule()
                ConnectionRow(item: item, id: "helper.serves." + item.id) { act(on: item) }
                    .disabled(!on && item.action?.step != .disconnect)
            }
            if let settings = store.helper.guests?.settings, !settings.isEmpty {
                Rule()
                SettingRow("Another app", help: "Paste these settings where the app lists its MCP servers.") {
                    Button(copied ? "Copied" : "Copy settings") { copied = copyText(settings) }
                        .accessibilityIdentifier("helper.serves.copy")
                }.disabled(!on)
            }
        }
        .task(id: copied) {
            guard copied, (try? await Task.sleep(for: .seconds(2))) != nil else { return }
            copied = false
        }
    }

    private func act(on item: FfiConnection) {
        switch item.action?.step {
        case .connect: store.askHelper(.connectGuest(item.id))
        case .disconnect: store.askHelper(.disconnectGuest(item.id))
        default: break
        }
    }
}
