import AppKit
import InflectCore
import SwiftUI

extension Style {
    static let allCases: [Style] = [.professional, .casual, .prompt]
    var name: String {
        switch self {
        case .professional: "Professional"
        case .casual: "Casual"
        case .prompt: "Prompt"
        }
    }
    /// The built-in mode a dictation in this style is written in.
    var modeId: ModeId {
        switch self {
        case .professional: "professional"
        case .casual: "casual"
        case .prompt: "prompt"
        }
    }
}

extension StyleRule {
    var examples: String? {
        switch id {
        case "mail": "Apple Mail, Gmail, LinkedIn"
        case "messages": "Messages, WhatsApp, Signal"
        case "chat": "Slack, Discord, Microsoft Teams"
        case "terminals": "Terminal, iTerm2, Ghostty"
        case "code": "VS Code, Cursor, Xcode"
        case "assistants": "T3 Code, ChatGPT, Claude"
        default: nil
        }
    }
}

/// An app that can get a rule of its own: one in the Dock that has a bundle id.
struct StyleCandidate: Identifiable {
    let id: String
    let name: String

    @MainActor static func running(excluding rules: [StyleRule]) -> [StyleCandidate] {
        let covered = Set(rules.filter { !$0.builtIn }.flatMap(\.apps))
        let apps = NSWorkspace.shared.runningApplications.filter { $0.activationPolicy == .regular }
        return apps.compactMap { app -> StyleCandidate? in
            guard let id = app.bundleIdentifier, id != Bundle.main.bundleIdentifier, !covered.contains(id) else { return nil }
            return StyleCandidate(id: id, name: app.localizedName ?? id)
        }.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    }
}

extension Store {
    func updateRule(_ id: String, _ change: @escaping (inout StyleRule) -> Void) {
        update { settings in
            guard let index = settings.appStyles.rules.firstIndex(where: { $0.id == id }) else { return }
            change(&settings.appStyles.rules[index])
        }
    }
    /// The style of a rule, or none while it is off and its apps get the mode of all other apps.
    func ruleStyle(_ rule: StyleRule) -> Binding<Style?> {
        Binding(get: { rule.enabled ? rule.style : nil }, set: { style in
            self.updateRule(rule.id) {
                $0.enabled = style != nil
                if let style { $0.style = style }
            }
        })
    }
    /// A rule of its own for `app`, checked before the built-in ones, in the Professional style
    /// until the user picks another.
    func addRule(for app: StyleCandidate) {
        update { settings in
            settings.appStyles.rules.append(StyleRule(id: "app-\(UUID().uuidString)", name: app.name, style: .professional,
                                                      enabled: true, apps: [app.id], sites: [], builtIn: false))
        }
    }
    /// That Auto picked the mode of `entry`, and why, when a rule did.
    func styleOrigin(_ entry: HistoryEntry) -> String? {
        guard let style = entry.style else { return nil }
        let rule = settings.appStyles.rules.first { $0.id == style.ruleId }?.name ?? style.ruleId
        return InflectCore.styleOrigin(style: style.style, rule: rule, appChanged: style.appChanged)
    }
    func removeRule(_ id: String) {
        update { $0.appStyles.rules.removeAll { $0.id == id && !$0.builtIn } }
    }
}

/// The apps Auto knows and the mode of each. While another mode is picked it is folded away, says
/// that it does nothing, and can still be changed.
struct AutoApps: View {
    @Environment(Store.self) private var store
    @State private var hover: String?
    @State private var shown: Bool

    init(shown: Bool = false) { _shown = State(initialValue: shown) }

    var body: some View {
        let used = store.settings.picked == .auto
        VStack(alignment: .leading, spacing: Space.inset) {
            HStack(alignment: .bottom, spacing: Space.gap) {
                VStack(alignment: .leading, spacing: Space.unit) {
                    Text(CoreCopy.autoApps).groupName()
                    if !used {
                        Text(autoAppsNotInUse(mode: store.pickedName)).font(Type.body).muted()
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                Spacer(minLength: 0)
                if !used { Button(shown ? CoreCopy.autoAppsHide : CoreCopy.autoAppsShow) { shown.toggle() } }
            }
            if used || shown {
                Card { rows }.foregroundStyle(used ? Onset.text : Onset.secondary)
            }
        }.motion(shown)
    }

    @ViewBuilder private var rows: some View {
        let rules = store.settings.appStyles.rules
        ForEach(rules.filter { !$0.builtIn } + rules.filter(\.builtIn), id: \.id) { rule in
            row(rule)
            Rule()
        }
        others
        Rule()
        SettingRow(CoreCopy.autoAddApp, help: CoreCopy.autoAddAppAbout) {
            MenuButton(CoreCopy.autoAddApp, value: CoreCopy.autoChooseApp) {
                let candidates = StyleCandidate.running(excluding: rules)
                if candidates.isEmpty { Text(CoreCopy.autoNoApps) }
                ForEach(candidates) { app in Button(app.name) { store.addRule(for: app) } }
            }
        }
    }

    /// The mode of every app without a rule. Raw is left out: it is a mode for every app.
    private var others: some View {
        let mode = store.binding(\.otherApps)
        let label = autoModeIn(app: CoreCopy.autoOtherApps)
        return SettingRow(CoreCopy.autoOtherApps) {
            MenuButton(label, value: store.modeName(mode.wrappedValue)) {
                Picker(label, selection: mode) {
                    ForEach(store.settings.modes.filter { $0.kind != .raw }) { Text($0.name).tag($0.id) }
                }.pickerStyle(.inline)
            }.accessibilityIdentifier("mode_for_other_apps")
        }
    }

    private func row(_ rule: StyleRule) -> some View {
        let style = store.ruleStyle(rule)
        let label = autoModeIn(app: rule.name)
        return SettingRow(rule.name, help: rule.examples) {
            if !rule.builtIn {
                Button("Remove \(rule.name)", systemImage: "trash") { store.removeRule(rule.id) }
                    .buttonStyle(.icon).help("Remove \(rule.name)").revealed(hover == rule.id)
            }
            MenuButton(label, value: style.wrappedValue?.name ?? CoreCopy.autoAsOtherApps) {
                Picker(label, selection: style) {
                    ForEach(Style.allCases, id: \.self) { Text($0.name).tag(Optional($0)) }
                    Text(CoreCopy.autoAsOtherApps).tag(Style?.none)
                }.pickerStyle(.inline)
            }
        }.contentShape(Rectangle())
            .onHover { inside in
                if inside { hover = rule.id } else if hover == rule.id { hover = nil }
            }
    }
}
