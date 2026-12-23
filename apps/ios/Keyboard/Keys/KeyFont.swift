import CoreText
import UIKit

/// The font of the keys: SF Compact, which Apple’s own keyboard uses.
///
/// iOS has no public name for it. `compact` below is what the system calls it inside, so an iOS
/// update can take it away or App Review can object. Without it the keys are drawn in SF Pro, which
/// also happens by itself when iOS gives no font for the name. To take it out, delete `compact` and
/// the lines in `make` down to the last one.
enum KeyFont {
    private static let compact = UIFontDescriptor.SystemDesign(rawValue: "NSCTFontUIFontDesignCompact")
    /// The weight axis of the font, “wght”.
    private static let weightAxis = NSNumber(value: 0x7767_6874)

    private struct Kind: Hashable { var size: CGFloat, isLight: Bool, isBold: Bool }
    private static var made: [Kind: UIFont] = [:]

    /// `isLight` is for lower case, which Apple draws between light and regular.
    static func font(size: CGFloat, isLight: Bool, isBold: Bool) -> UIFont {
        let kind = Kind(size: size, isLight: isLight, isBold: isBold)
        if let font = made[kind] { return font }
        let font = make(size: size, isLight: isLight, isBold: isBold)
        made[kind] = font
        return font
    }

    private static func make(size: CGFloat, isLight: Bool, isBold: Bool) -> UIFont {
        if let design = UIFont.systemFont(ofSize: size).fontDescriptor.withDesign(compact) {
            let variation = UIFontDescriptor.AttributeName(rawValue: kCTFontVariationAttribute as String)
            let weight: CGFloat? = isBold ? (isLight ? 560 : 590) : isLight ? 422 : nil
            return UIFont(descriptor: weight.map { design.addingAttributes([variation: [weightAxis: $0]]) } ?? design, size: size)
        }
        // The capitals and digits of SF Pro are larger than those of SF Compact.
        return .systemFont(ofSize: isLight ? size : size * 22 / 23, weight: isBold ? .semibold : .regular)
    }
}
