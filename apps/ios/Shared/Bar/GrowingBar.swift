import SwiftUI

/// The recording bar on its way out of the Dictate button: at 0 it lies under the button, at 1 it
/// fills the bar.
nonisolated struct GrowingBar: InsettableShape {
    var growth: CGFloat
    var radius: CGFloat
    /// The size of Dictate, and how far it is from the end of the bar.
    let button: CGSize
    let inset: CGFloat
    private var stroke: CGFloat = 0

    init(growth: CGFloat, radius: CGFloat, button: CGSize, inset: CGFloat) {
        (self.growth, self.radius, self.button, self.inset) = (growth, radius, button, inset)
    }

    var animatableData: AnimatablePair<CGFloat, CGFloat> {
        get { .init(growth, radius) }
        set { (growth, radius) = (newValue.first, newValue.second) }
    }

    func path(in rect: CGRect) -> Path {
        let away = 1 - growth
        let width = rect.width - (rect.width - button.width) * away
        let height = rect.height - (rect.height - button.height) * away
        let frame = CGRect(
            x: rect.maxX - inset * away - width, y: rect.midY - height / 2, width: width, height: height
        ).insetBy(dx: stroke, dy: stroke)
        return Path(roundedRect: frame, cornerRadius: max(0, min(radius, height / 2) - stroke), style: .circular)
    }

    func inset(by amount: CGFloat) -> GrowingBar {
        var shape = self
        shape.stroke += amount
        return shape
    }
}

/// The outline of the bar and of the piece beside it.
nonisolated struct BarPieces: Shape {
    var side: CGFloat
    var gap: CGFloat
    let sideHeight: CGFloat
    var radius: CGFloat

    var animatableData: AnimatablePair<CGFloat, AnimatablePair<CGFloat, CGFloat>> {
        get { .init(side, .init(gap, radius)) }
        set { (side, gap, radius) = (newValue.first, newValue.second.first, newValue.second.second) }
    }

    func path(in rect: CGRect) -> Path {
        let start = side + gap
        return Path { path in
            path.addPath(Self.piece(
                CGRect(x: rect.minX, y: rect.maxY - sideHeight, width: side, height: sideHeight), radius: sideHeight / 2))
            path.addPath(Self.piece(
                CGRect(x: rect.minX + start, y: rect.minY, width: rect.width - start, height: rect.height), radius: radius))
        }
    }

    private static func piece(_ rect: CGRect, radius: CGFloat) -> Path {
        Path(roundedRect: rect, cornerRadius: min(radius, rect.width / 2, rect.height / 2), style: .circular)
    }
}
