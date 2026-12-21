import Foundation

enum SectionName: String, CaseIterable {
    case history = "History", modes = "Modes", vocabulary = "Vocabulary"
    case models = "Models", providers = "Providers", settings = "Settings"

    var symbol: String {
        switch self {
        case .history: "clock.arrow.circlepath"
        case .modes: "slider.horizontal.3"
        case .vocabulary: "book"
        case .models: "square.3.layers.3d"
        case .providers: "point.3.connected.trianglepath.dotted"
        case .settings: "gearshape"
        }
    }
}

enum SettingsTab: String, CaseIterable {
    case general = "General", privacy = "Privacy & storage", about = "About"
}
