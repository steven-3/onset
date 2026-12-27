import Foundation

enum SectionName: String, CaseIterable {
    case history = "History", modes = "Modes", vocabulary = "Vocabulary"
    case models = "Models", settings = "Settings"

    var symbol: String {
        switch self {
        case .history: "clock.arrow.circlepath"
        case .modes: "slider.horizontal.3"
        case .vocabulary: "book.closed"
        case .models: "square.2.layers.3d"
        case .settings: "gearshape"
        }
    }
}

enum SettingsTab: String, CaseIterable {
    case general = "General", helper = "Helper", privacy = "Privacy", about = "About"
}

extension Store {
    /// Where the model that rewrites and the connected services are set up.
    func openLanguageModels() {
        modelKind = .llm
        section = .models
    }
}
