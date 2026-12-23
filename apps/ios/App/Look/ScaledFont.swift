import SwiftUI

/// A size the system has no text style for, growing with the user’s text size like its neighbours do.
private struct ScaledFont: ViewModifier {
    @ScaledMetric private var size: CGFloat
    let weight: Font.Weight
    let lineRatio: CGFloat
    let largest: CGFloat

    init(size: CGFloat, line: CGFloat, weight: Font.Weight, like style: Font.TextStyle, largest: CGFloat) {
        _size = ScaledMetric(wrappedValue: size, relativeTo: style)
        (self.weight, lineRatio, self.largest) = (weight, line / size, largest)
    }

    func body(content: Content) -> some View {
        let size = min(size, largest)
        // The system font sets its lines at 1.193 of its size.
        content.font(.system(size: size, weight: weight)).lineSpacing(size * max(0, lineRatio - 1.193))
    }
}

extension View {
    func scaledFont(
        _ size: CGFloat, line: CGFloat, weight: Font.Weight,
        like style: Font.TextStyle = .largeTitle, largest: CGFloat = .infinity
    ) -> some View {
        modifier(ScaledFont(size: size, line: line, weight: weight, like: style, largest: largest))
    }
}
