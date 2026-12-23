import SwiftUI
import Testing
@testable import Onset

struct WaveformDrawingTests {
    private typealias Drawing = (inout GraphicsContext, CGSize) -> Void
    private nonisolated final class Kept: @unchecked Sendable { var context: GraphicsContext? }

    /// The closure a view hands to `Canvas`.
    private func drawing(in view: Any) -> Drawing? {
        for part in Mirror(reflecting: view).children {
            if let found = part.value as? Drawing ?? drawing(in: part.value) { return found }
        }
        return nil
    }

    /// SwiftUI draws on a thread of its own while something moves. Swift ends the process there when
    /// the closure belongs to the main actor.
    @Test func theBarsCanBeDrawnOnEveryThread() async throws {
        // Without a bar: outside of a real drawing, the Mac waits for ever for a colour.
        let bars = WaveBars(picture: WavePicture(levels: []), strength: 1)
        nonisolated(unsafe) let draw = try #require(drawing(in: bars.body))
        let kept = Kept()
        let canvas = Canvas { @Sendable context, _ in kept.context = context }
        #expect(ImageRenderer(content: canvas.frame(width: 60, height: 30)).cgImage != nil)
        let wasDrawn = await Task.detached {
            guard var context = kept.context else { return false }
            draw(&context, CGSize(width: 60, height: 30))
            return true
        }.value
        #expect(wasDrawn)
    }
}
