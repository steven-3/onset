import UIKit

/// The colours, weights and pictures of the keys for one appearance.
struct KeyStyle {
    let key: CGColor
    let pressed: CGColor
    let popover: CGColor
    let label: UIColor
    let quiet: UIColor
    let inverse: UIColor
    let radius: CGFloat
    private let look: Look

    private struct Look: Hashable {
        var isDark: Bool, isBold: Bool, isHighContrast: Bool
        var scale: CGFloat
    }

    init(traits: UITraitCollection, isLandscape: Bool) {
        let isDark = traits.userInterfaceStyle == .dark
        func resolved(_ color: UIColor) -> UIColor { color.resolvedColor(with: traits) }
        key = resolved(Tokens.Colors.key.uiColor).cgColor
        pressed = resolved(Tokens.Colors.keyPressed.uiColor).cgColor
        // Solid, because the letter below would shine through.
        popover = resolved(isDark ? .systemGray3 : .systemBackground).cgColor
        label = resolved(.label)
        quiet = resolved(traits.accessibilityContrast == .high ? .label : .secondaryLabel)
        inverse = resolved(.systemBackground)
        radius = isLandscape ? Tokens.Size.keyRadiusLandscape : Tokens.Size.keyRadius
        look = Look(isDark: isDark, isBold: traits.legibilityWeight == .bold,
                    isHighContrast: traits.accessibilityContrast == .high, scale: max(1, traits.displayScale))
    }

    struct Picture {
        var image: CGImage
        var size: CGSize
        var scale: CGFloat
    }

    private struct Entry: Hashable {
        var face: KeyFace
        var look: Look
        var isInverse: Bool
    }
    private static var pictures: [Entry: Picture] = [:]

    /// The face as a small picture, drawn once.
    func picture(of face: KeyFace, isInverse: Bool = false) -> Picture? {
        let entry = Entry(face: face, look: look, isInverse: isInverse)
        if let picture = Self.pictures[entry] { return picture }
        // Two appearances of every layer are about 200.
        if Self.pictures.count > 250 { Self.pictures.removeAll() }
        guard let picture = draw(face, color: isInverse ? inverse : face.isQuiet ? quiet : label) else { return nil }
        Self.pictures[entry] = picture
        return picture
    }

    private func draw(_ face: KeyFace, color: UIColor) -> Picture? {
        let weight: UIFont.Weight = look.isBold ? .semibold : .regular
        let format = UIGraphicsImageRendererFormat()
        format.scale = look.scale
        format.preferredRange = .standard
        let image: UIImage
        switch face.content {
        case .symbol(let name):
            let configuration = UIImage.SymbolConfiguration(pointSize: face.size, weight: look.isBold ? .bold : .medium)
            guard let symbol = UIImage(systemName: name, withConfiguration: configuration)?
                .withTintColor(color, renderingMode: .alwaysOriginal) else { return nil }
            image = UIGraphicsImageRenderer(size: symbol.size, format: format).image { _ in symbol.draw(at: .zero) }
        case .text(let text):
            let string = NSAttributedString(string: text, attributes: [
                .font: UIFont.systemFont(ofSize: face.size, weight: weight), .foregroundColor: color,
            ])
            let size = string.size()
            image = UIGraphicsImageRenderer(size: CGSize(width: ceil(size.width) + 2, height: ceil(size.height)), format: format)
                .image { _ in string.draw(at: CGPoint(x: 1, y: 0)) }
        }
        return image.cgImage.map { Picture(image: $0, size: image.size, scale: image.scale) }
    }
}
