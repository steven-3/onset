import SwiftUI

struct AboutScreen: View {
    static var version: String {
        let info = Bundle.main.infoDictionary
        let version = info?["CFBundleShortVersionString"] as? String ?? ""
        let build = info?["CFBundleVersion"] as? String ?? ""
        return "\(version) (\(build))"
    }

    var body: some View {
        CardList {
            Section {
                LabeledContent("Version") { Text(Self.version).foregroundStyle(Palette.muted) }
                NavigationLink("Licenses", value: SettingsPage.licenses)
                NavigationLink("Dictation starts", value: SettingsPage.starts)
            }
            Section {
                Text("Your speech becomes text on this iPhone. Onset has no account, no ads and no tracking, and never sends what you say or type.")
                Text("Languages are downloaded from Apple. Notes, History and Vocabulary stay on this iPhone, and in its backups if you make them.")
            } header: {
                CardTitle("Privacy")
            }
            Section { NavigationLink("Compare with Apple’s keyboard", value: SettingsPage.compare) }
            Section {
                Text("Speech recognition by Apple. Text rules by Onset.")
            } header: {
                CardTitle("Credits")
            }
        }
        .navigationTitle("About Onset")
        .navigationBarTitleDisplayMode(.inline)
    }
}
