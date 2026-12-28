import Foundation

enum SectionName: String, CaseIterable {
    case history = "History", modes = "Modes", vocabulary = "Vocabulary"
    case models = "Models", buddy = "Buddy", settings = "Settings"

    var symbol: String {
        switch self {
        case .history: "clock.arrow.circlepath"
        case .modes: "slider.horizontal.3"
        case .vocabulary: "character.book.closed"
        case .models: "square.stack.3d.up"
        case .buddy: "waveform.bubble"
        case .settings: "gearshape"
        }
    }
}

enum SettingsTab: String, CaseIterable {
    case general = "General", privacy = "Privacy", about = "About"
}

extension Store {
    /// Where the model that rewrites and the connected services are set up.
    func openLanguageModels() {
        modelKind = .llm
        section = .models
    }
}
