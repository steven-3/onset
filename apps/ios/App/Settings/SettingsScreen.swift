import SwiftUI

extension SettingsPage {
    @ViewBuilder var screen: some View {
        switch self {
        case .all: SettingsScreen()
        case .keyboard: KeyboardSettings()
        case .microphone: MicrophoneSettings()
        case .speech: SpeechSettings()
        case .about: AboutScreen()
        case .licences: LicencesScreen()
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
                link("Keyboard", "keyboard", settings.keyboardSeen == nil ? "Off" : "On", .keyboard)
                link("Microphone", "mic", MicrophoneSettings.summary(settings.readyMinutes), .microphone)
                link("Speech", "waveform", SpeechLanguage.name(settings.language, withRegion: false), .speech)
            }
            Section {
                Toggle(isOn: $settings.smartFormatting) {
                    SettingLabelView(SettingWords.label("smart_formatting"), "pencil")
                }
            } footer: {
                Footnote(SettingWords.help("smart_formatting"))
            }
            Section {
                Toggle(isOn: $settings.saveHistory) {
                    SettingLabelView(SettingWords.label("history.enabled"), "clock")
                }
                Picker(selection: keepDays) {
                    ForEach(AppSettings.keepChoices, id: \.self) { Text(Self.name(days: $0)).tag($0) }
                } label: {
                    SettingLabelView(SettingWords.label("history.retention_days"), "checkmark.shield")
                }
                .tint(Palette.muted)
            } footer: {
                Footnote("\(SettingWords.help("history.enabled")) Notes are kept until you delete them.")
            }
            Section { link("About Onset", "info.circle", "", .about) }
        }
        .listSectionSpacing(22)
        .navigationTitle("Settings")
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

    private func link(_ title: String, _ symbol: String, _ value: String, _ page: SettingsPage) -> some View {
        NavigationLink(value: page) {
            LabeledContent {
                Text(value).foregroundStyle(Palette.muted)
            } label: {
                SettingLabelView(title, symbol)
            }
        }
    }
}

struct SettingLabelView: View {
    let title: String
    let symbol: String
    init(_ title: String, _ symbol: String) { (self.title, self.symbol) = (title, symbol) }

    var body: some View {
        Label { Text(title) } icon: { Image(systemName: symbol).foregroundStyle(Palette.muted) }
    }
}
