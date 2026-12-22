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
    }
}
