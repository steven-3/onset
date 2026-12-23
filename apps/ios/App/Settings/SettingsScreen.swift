import SwiftUI

extension SettingsPage {
    @ViewBuilder var screen: some View {
        switch self {
        case .all: SettingsScreen()
        case .keyboard: KeyboardSettings()
        case .microphone: MicrophoneSettings()
        case .speech: SpeechSettings()
        case .about: AboutScreen()
        case .licenses: LicensesScreen()
        case .compare: CompareKeyboards()
        case .starts: StartsScreen()
        }
    }
}

struct SettingsScreen: View {
    @Environment(AppModel.self) private var model
    /// A shorter time the user picked that would delete dictations. Asked before it happens.
    @State private var shorter: Int?
    @State private var asksToDelete = false

    var body: some View {
        @Bindable var settings = model.settings
        CardList {
            Section {
                link("Keyboard", settings.keyboardSeen == nil ? "Off" : "On", .keyboard)
                link("Microphone", MicrophoneSettings.summary(settings.readyMinutes), .microphone)
                link("Speech", SpeechLanguage.name(settings.language, withRegion: false), .speech)
                SettingSwitch("smart_formatting", isOn: $settings.smartFormatting)
            } header: {
                CardTitle(said.dictation)
            }
            Section {
                Toggle(SettingWords.label("history.enabled"), isOn: $settings.saveHistory)
                Picker(SettingWords.label("history.retention_days"), selection: keepDays) {
                    ForEach(AppSettings.keepChoices, id: \.self) { Text(Self.name(days: $0)).tag($0) }
                }
                .tint(Palette.muted)
            } header: {
                CardTitle(said.history)
            } footer: {
                Footnote("\(SettingWords.help("history.enabled")) Notes are kept until you delete them.")
            }
            Section { NavigationLink("About Onset", value: SettingsPage.about) }
        }
        .navigationTitle("Settings")
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .confirmationDialog(question, isPresented: $asksToDelete, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { keep(shorter) }
        }
    }

    private var question: String {
        let count = model.library.count(olderThan: shorter)
        return "Delete \(count) \(count == 1 ? "dictation" : "dictations") older than \(Self.name(days: shorter))?"
    }

    private var keepDays: Binding<Int?> {
        Binding { model.settings.keepDays } set: { days in
            if model.library.count(olderThan: days) == 0 { return keep(days) }
            (shorter, asksToDelete) = (days, true)
        }
    }

    private func keep(_ days: Int?) {
        model.settings.keepDays = days
        Task { await model.library.refresh(keepDays: days) }
    }

    private static func name(days: Int?) -> String {
        switch days {
        case nil: "Forever"
        case 365: "1 year"
        case let days?: "\(days) days"
        }
    }

    private func link(_ title: String, _ value: String, _ page: SettingsPage) -> some View {
        NavigationLink(value: page) {
            LabeledContent(title) { Text(value).foregroundStyle(Palette.muted) }
        }
    }
}

/// A switch with its label and help line from the engine.
struct SettingSwitch: View {
    let id: String
    @Binding var isOn: Bool
    init(_ id: String, isOn: Binding<Bool>) { (self.id, _isOn) = (id, isOn) }

    var body: some View {
        Toggle(isOn: $isOn) { TwoLines(name: SettingWords.label(id), line: SettingWords.help(id)) }
    }
}
