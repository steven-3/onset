import SwiftUI

/// What Buddy shows, whom he asks for it, and the place he remembers.
struct ShownGroup: View {
    @Environment(Store.self) private var store
    private static let source = URL(string: "https://open-meteo.com/")!
    private static let licence = URL(string: "https://open-meteo.com/en/licence")!

    var body: some View {
        CardGroup("What Buddy can show", about: "Ask “What’s on this week?”, “What’s the weather in Lisbon?”, “What does a capybara look like?”, “Show me sushi in Lisbon”, “What did I say about the invoice?” or “How much battery do I have left?” None of it needs an account. What you dictated and how your Mac is stay on this Mac. Open-Meteo gets the name of the place, Wikipedia what you want to see, Apple Maps what you look for and where, and none of them anything else.") {
            if let place = store.settings.helper.weatherPlace {
                SettingRow("Weather in \(place)", help: "Buddy uses it when you name no place. He never looks where you are.") {
                    Button("Forget") { store.askHelper(.forgetPlace) }.buttonStyle(.quiet)
                }
                Rule()
            }
            SettingRow("Weather data", help: "Onset picks and rounds the numbers.") {
                HStack(spacing: Space.gap) {
                    Link("Open-Meteo", destination: Self.source)
                    Link("CC BY 4.0", destination: Self.licence)
                }.font(Type.body)
            }
        }
    }
}
