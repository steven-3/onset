import UIKit

/// Stand-in: no keys. The real one comes from the keys’ branch, at this path.
final class KeySurface: UIView {
    init() { super.init(frame: .zero) }
    required init?(coder: NSCoder) { nil }

    var shown = KeyLayer.compact
    var isShifted = false
    var isCapsLocked = false
    var returnKeyLabel: String?
    var showsGlobe = false
    var onEvent: ((KeyEvent) -> Void)?
    var onGlobe: ((UIView, UIEvent) -> Void)?
}
