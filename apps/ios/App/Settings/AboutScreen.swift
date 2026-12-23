import SwiftUI

struct AboutScreen: View {
    private var version: String {
        let info = Bundle.main.infoDictionary
        let version = info?["CFBundleShortVersionString"] as? String ?? ""
        let build = info?["CFBundleVersion"] as? String ?? ""
        return "\(version) (\(build))"
    }

    var body: some View {
        CardList {
            Section {
                LabeledContent("Version") { Text(version).foregroundStyle(Palette.muted) }
                NavigationLink("Licences", value: SettingsPage.licences)
            }
            Section {
                Text("Your speech becomes text on this iPhone. Onset has no account, no ads and no tracking, and never sends what you say or type.")
                Text("Languages are downloaded from Apple. Notes, History and Vocabulary stay on this iPhone, and in its backups if you make them.")
            } header: {
                CardTitle("Privacy")
            }
            Section {
                Text("Speech recognition by Apple. Text rules by Onset.")
            } header: {
                CardTitle("Credits")
            }
        }
        .navigationTitle("About Onset")
    }
}

/// Onset’s own licence, and the notices of what it is built with.
struct LicencesScreen: View {
    @State private var notices = "Onset is open source, under the MIT licence."

    var body: some View {
        ScrollView {
            Text(notices)
                .font(.help)
                .foregroundStyle(Palette.text)
                .textSelection(.enabled)
                .frame(maxWidth: Tokens.Size.readableWidth, alignment: .leading)
                .padding(Tokens.Space.menu)
                .frame(maxWidth: .infinity)
        }
        .background(Palette.canvas)
        .navigationTitle("Licences")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            let files = ["LICENSE", "THIRD_PARTY.md"]
                .compactMap { Bundle.main.url(forResource: $0, withExtension: nil) }
                .compactMap { try? String(contentsOf: $0, encoding: .utf8) }
            if !files.isEmpty { notices = files.joined(separator: "\n\n") }
        }
    }
}
