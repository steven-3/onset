import FoundationModels
import SwiftUI

/// The switch for Apple Intelligence, on the phones that have it.
struct AppleRewriting: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var settings = model.settings
        switch SystemLanguageModel.default.availability {
        case .available:
            Section {
                Toggle(SettingWords.label("rewrite_with_apple_intelligence"), isOn: $settings.rewritesWithApple)
            } footer: {
                Footnote(SettingWords.help("rewrite_with_apple_intelligence"))
            }
        case .unavailable(.appleIntelligenceNotEnabled):
            Section {
                LabeledContent(SettingWords.label("rewrite_with_apple_intelligence"), value: "Off")
            } footer: {
                Footnote("Turn on Apple Intelligence in Settings to improve Professional and Prompt.")
            }
        default:
            EmptyView()
        }
    }
}

struct Footnote: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View { Text(text).font(.footnote).foregroundStyle(Palette.muted) }
}
