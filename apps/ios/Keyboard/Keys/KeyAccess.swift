import UIKit

/// One key for VoiceOver, Voice Control and Switch Control.
///
/// `keyboardKey` is what makes VoiceOver offer its typing modes: with standard typing a double tap
/// types, with touch typing the lift does.
final class KeyElement: UIAccessibilityElement {
    private let kind: KeyKind
    private weak var surface: KeySurface?

    init(_ key: KeyLayout.Key, on surface: KeySurface) {
        kind = key.kind
        self.surface = surface
        super.init(accessibilityContainer: surface)
        let isCapital = surface.isShifted || surface.isCapsLocked
        accessibilityFrameInContainerSpace = key.touchArea
        accessibilityLabel = kind.spokenName(isCapital: isCapital, returnKey: surface.returnKey)
        accessibilityTraits = .keyboardKey
        // Apple’s keyboard has a key of the same name.
        if kind == .emoji { accessibilityIdentifier = "onset-emoji" }
        if kind == .returnKey, !surface.returnKey.isEnabled { accessibilityTraits.insert(.notEnabled) }
        if case .shift = kind {
            accessibilityValue = surface.isCapsLocked ? "Caps lock" : surface.isShifted ? "On" : nil
            if isCapital { accessibilityTraits.insert(.selected) }
        }
        accessibilityUserInputLabels = Self.saidAs(kind, label: accessibilityLabel)
    }

    override func accessibilityActivate() -> Bool {
        guard let surface else { return false }
        surface.press(kind)
        return true
    }

    /// The accents of a held key, as actions.
    override var accessibilityCustomActions: [UIAccessibilityCustomAction]? {
        get {
            guard let surface, let index = surface.layout.index(of: kind),
                  let options = KeyOptions(for: surface.layout.keys[index], uppercase: surface.isShifted || surface.isCapsLocked,
                                           in: surface.layout) else { return nil }
            return options.items.filter { $0.lowercased() != kind.spokenCharacter }.map { text in
                UIAccessibilityCustomAction(name: text) { [weak surface] _ in
                    surface?.onEvent?(.character(text, candidates: [:]))
                    return true
                }
            }
        }
        set {}
    }

    /// The words on the key come first: people say what they see.
    private static func saidAs(_ kind: KeyKind, label: String?) -> [String] {
        let seen: String? = switch kind {
        case .character(let text): text
        case .layer(.numbers): "123"
        case .layer(.letters), .resize(.full): "ABC"
        default: nil
        }
        return [seen, label].compactMap(\.self)
    }
}

private extension KeyKind {
    var spokenCharacter: String? { if case .character(let text) = self { text } else { nil } }
}

/// A trackpad or mouse lights up the key below it.
extension KeySurface: UIPointerInteractionDelegate {
    func pointerInteraction(_ interaction: UIPointerInteraction, regionFor request: UIPointerRegionRequest,
                            defaultRegion: UIPointerRegion) -> UIPointerRegion? {
        layout.index(at: request.location).map { UIPointerRegion(rect: layout.keys[$0].touchArea, identifier: $0) }
    }

    func pointerInteraction(_ interaction: UIPointerInteraction, styleFor region: UIPointerRegion) -> UIPointerStyle? {
        guard let index = region.identifier as? Int, layout.keys.indices.contains(index) else { return nil }
        return UIPointerStyle(shape: .roundedRect(layout.keys[index].frame, radius: Tokens.Size.keyRadius))
    }
}
