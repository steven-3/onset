import SwiftUI
import Testing
@testable import Onset

#if canImport(UIKit)
private typealias SystemColor = UIColor
#else
private typealias SystemColor = NSColor
#endif

struct PaletteTests {
    /// SwiftUI asks for colours on a thread of its own while something moves.
    @Test func aColourIsKnownOnEveryThread() async {
        let color = Palette.accent
        #expect(await Task.detached { SystemColor(color).cgColor.alpha }.value == 1)
    }
}
