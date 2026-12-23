import UIKit

extension FieldRules {
    /// What the text field of the app asks for: `textDocumentProxy` in the keyboard.
    init(_ traits: UITextInputTraits) {
        capitals = switch traits.autocapitalizationType ?? .sentences {
        case .none: .none
        case .words: .words
        case .allCharacters: .all
        default: .sentences
        }
        let isAddress = switch traits.keyboardType ?? .default {
        case .URL, .emailAddress, .numberPad, .phonePad, .decimalPad, .asciiCapableNumberPad: true
        default: false
        }
        if isAddress { capitals = .none }
        corrects = traits.autocorrectionType != .no && !isAddress
        curlsQuotes = traits.smartQuotesType != .no && !isAddress
        joinsDashes = traits.smartDashesType != .no && !isAddress
        joinsDots = joinsDashes
        addsSpaces = !isAddress
    }
}

extension FieldKind {
    init(_ traits: UITextInputTraits) {
        self = switch traits.keyboardType ?? .default {
        case .emailAddress: .email
        case .URL: .address
        case .webSearch: .webSearch
        default: .text
        }
    }
}

extension ReturnKey {
    init(_ traits: UITextInputTraits, hasText: Bool) {
        (symbol, name, isMain) = switch traits.returnKeyType ?? .default {
        case .search, .google, .yahoo: ("magnifyingglass", "Search", true)
        case .send: ("arrow.up", "Send", true)
        case .go: ("arrow.right", "Go", true)
        case .done: ("checkmark", "Done", true)
        case .join: ("arrow.right", "Join", true)
        case .route: ("arrow.right", "Route", true)
        case .emergencyCall: ("phone", "Emergency call", true)
        case .next: ("chevron.right", "Next", false)
        case .continue: ("chevron.right", "Continue", false)
        default: ("return", "Return", false)
        }
        isEnabled = hasText || traits.enablesReturnKeyAutomatically != true
    }
}
