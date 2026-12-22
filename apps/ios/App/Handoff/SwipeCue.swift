import SwiftUI

/// Shows the swipe along the bottom edge that leads back to the app before this one. It moves three
/// times, then rests. Only a picture: the swipe itself belongs to iOS.
struct SwipeCue: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var began = Date.now
    @State private var hasRested = false

    private static let size = 40.0
    private static let travel = 1.2, rest = 0.8, rounds = 3

    var body: some View {
        TimelineView(.animation(paused: reduceMotion || hasRested)) { timeline in
            let place = reduceMotion || hasRested ? 1 : Self.place(at: timeline.date.timeIntervalSince(began))
            GeometryReader { space in
                let far = max(0, space.size.width - Self.size - 8)
                ZStack(alignment: .leading) {
                    Capsule().fill(LinearGradient(
                        colors: [.clear, Palette.inset], startPoint: .init(x: 0.1, y: 0.5), endPoint: .trailing))
                    Capsule()
                        .fill(LinearGradient(
                            colors: [Palette.text.opacity(0), Palette.text.opacity(0.32)],
                            startPoint: .leading, endPoint: .trailing))
                        .frame(width: Self.size + far * place, height: Self.size)
                        .padding(.leading, 4)
                    Circle().fill(Palette.text)
                        .overlay {
                            Image(systemName: "chevron.right").font(.system(size: 17, weight: .semibold))
                                .foregroundStyle(Palette.canvas)
                        }
                        .frame(width: Self.size, height: Self.size)
                        .offset(x: 4 + far * place)
                }
            }
        }
        .frame(height: Self.size + 8)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .task {
            try? await Task.sleep(for: .seconds((Self.travel + Self.rest) * Double(Self.rounds)))
            hasRested = true
        }
    }

    /// 0 at the left, 1 at the right.
    static func place(at seconds: Double) -> Double {
        let round = travel + rest
        guard seconds < round * Double(rounds) else { return 1 }
        let part = min(1, max(0, seconds.truncatingRemainder(dividingBy: round)) / travel)
        // Slow at both ends, as a hand moves.
        return part * part * (3 - 2 * part)
    }
}
