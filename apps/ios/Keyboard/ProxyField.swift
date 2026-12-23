import UIKit

/// The text field of the app underneath, through iOS.
final class ProxyField: TypingField {
    private weak var controller: UIInputViewController?
    private let onWrite: () -> Void
    init(_ controller: UIInputViewController, onWrite: @escaping () -> Void = {}) {
        (self.controller, self.onWrite) = (controller, onWrite)
    }

    var proxy: (any UITextDocumentProxy)? { controller?.textDocumentProxy }

    var textBeforeCursor: String? { proxy?.documentContextBeforeInput }
    var textAfterCursor: String? { proxy?.documentContextAfterInput }
    var selectedText: String? { proxy?.selectedText }

    /// Asked for by selector: between two fields iOS may have none, and the imported property
    /// would crash on that.
    var fieldID: UUID? {
        guard let proxy = proxy as? NSObject else { return nil }
        let getter = #selector(getter: UITextDocumentProxy.documentIdentifier)
        guard proxy.responds(to: getter) else { return nil }
        return proxy.perform(getter)?.takeUnretainedValue() as? UUID
    }

    func insertText(_ text: String) {
        proxy?.insertText(text)
        onWrite()
    }
    func deleteBackward() {
        proxy?.deleteBackward()
        onWrite()
    }
    func moveCursor(by offset: Int) { proxy?.adjustTextPosition(byCharacterOffset: offset) }

    var takesLiveWords: Bool {
        guard let proxy, !isPrivate else { return false }
        // A field with text that shows none of it cannot be checked, and so not corrected.
        let showsNothing = (textBeforeCursor ?? "").isEmpty && (textAfterCursor ?? "").isEmpty
            && (selectedText ?? "").isEmpty
        return !(proxy.hasText && showsNothing)
    }

    /// Also a password that is shown, which iOS leaves to Onset’s keyboard. Only the app that made
    /// the field can say that it is one.
    var isPrivate: Bool {
        proxy?.isSecureTextEntry == true || (proxy?.textContentType ?? nil).map(Self.privateContent.contains) == true
    }

    /// What the field asks of typing. Passwords are typed as they are.
    var rules: FieldRules? {
        guard let proxy else { return nil }
        guard isPrivate else { return FieldRules(proxy) }
        return FieldRules(capitals: .none, corrects: false, curlsQuotes: false, joinsDashes: false, joinsDots: false, addsSpaces: false)
    }

    var wantsNumbers: Bool {
        switch proxy?.keyboardType {
        case .numberPad, .phonePad, .decimalPad, .asciiCapableNumberPad, .numbersAndPunctuation: true
        default: false
        }
    }

    /// `hasTyped`: iOS tells late about what this keyboard wrote.
    func returnKey(hasTyped: Bool) -> ReturnKey {
        guard let proxy else { return ReturnKey() }
        return ReturnKey(proxy, hasText: hasTyped || proxy.hasText || textAfterCursor?.isEmpty == false || selectedText?.isEmpty == false)
    }

    private static let privateContent: Set<UITextContentType> = [
        .oneTimeCode, .password, .newPassword, .creditCardNumber, .creditCardSecurityCode,
        .creditCardExpiration, .creditCardExpirationMonth, .creditCardExpirationYear,
    ]
}
