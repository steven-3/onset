import AppKit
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
    /// The style of a rule, or none while it is off and its apps get the selected mode.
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
    /// Which rule chose the style of `entry`, when one did.
    func styleOrigin(_ entry: HistoryEntry) -> String? {
        guard let style = entry.style else { return nil }
        let rule = settings.appStyles.rules.first { $0.id == style.ruleId }?.name ?? style.ruleId
        if style.appChanged {
            return "Not \(style.style.name): the words went to another app than the \(rule) rule names"
        }
        return "\(style.style.name), chosen for the app by the \(rule) rule"
    }
    func removeRule(_ id: String) {
        update { $0.appStyles.rules.removeAll { $0.id == id && !$0.builtIn } }
    }
}

/// The switch in Settings and in Modes.
struct AppStyleSwitch: View {
    @Environment(Store.self) private var store
    var body: some View { SettingToggle("app_styles.enabled", store.binding(\.appStyles.enabled)) }
}

/// Which apps get a mode of their own, and which one.
struct AppStyleRules: View {
    @Environment(Store.self) private var store
    @State private var hover: String?

    var body: some View {
        CardGroup(SettingMeta.groupLabel("app_styles.enabled")) {
            AppStyleSwitch()
            if store.settings.appStyles.enabled {
                let rules = store.settings.appStyles.rules
                ForEach(rules.filter { !$0.builtIn } + rules.filter(\.builtIn), id: \.id) { rule in
                    Rule()
                    row(rule)
                }
                Rule()
                SettingRow("Add an app", help: "Choose an open app to give it its own style.") {
                    MenuButton("Add an app", value: "Choose app") {
                        let candidates = StyleCandidate.running(excluding: rules)
                        if candidates.isEmpty { Text("No other open apps") }
                        ForEach(candidates) { app in Button(app.name) { store.addRule(for: app) } }
                    }
                }
            }
        }
    }

    private func row(_ rule: StyleRule) -> some View {
        let style = store.ruleStyle(rule)
        return SettingRow(rule.name, help: rule.examples) {
            if !rule.builtIn {
                Button("Remove \(rule.name)", systemImage: "trash") { store.removeRule(rule.id) }
                    .buttonStyle(.icon).help("Remove \(rule.name)").revealed(hover == rule.id)
            }
            MenuButton("Style for \(rule.name)", value: style.wrappedValue?.name ?? "Selected mode") {
                Picker("Style for \(rule.name)", selection: style) {
                    ForEach(Style.allCases, id: \.self) { Text($0.name).tag(Optional($0)) }
                    Text("Selected mode").tag(Style?.none)
                }.pickerStyle(.inline)
            }
        }.contentShape(Rectangle())
            .onHover { inside in
                if inside { hover = rule.id } else if hover == rule.id { hover = nil }
            }
    }
}
