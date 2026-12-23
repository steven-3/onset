import Foundation
import Testing
@testable import Onset

@MainActor
struct KeyboardShapeTests {
    private func memory() -> KeyboardMemory { KeyboardMemory(UserDefaults(suiteName: "shape-\(UUID().uuidString)")!) }

    @Test(arguments: [
        (KeyboardSize.compact, false, 0, CGFloat(160), CGFloat(188)), (.full, false, 0, 274, 308),
        (.compact, true, 0, 80, 104), (.full, true, 0, 202, 226), (.compact, false, 3, 172, 212),
    ]) func theKeyboardIsAsTallAsDrawn(
        size: KeyboardSize, isLandscape: Bool, step: Int, height: CGFloat, tall: CGFloat
    ) {
        let metrics = BarMetrics(size: size, isLandscape: isLandscape, textStep: step)
        #expect(metrics.keyboardHeight(isTall: false) == height)
        #expect(metrics.keyboardHeight(isTall: true) == tall)
    }

    @Test func anIPadKeepsItsHeights() {
        #expect(BarMetrics(size: .full, isPad: true).keyboardHeight(isTall: false) == 265)
        #expect(BarMetrics(size: .compact, isPad: true).keyboardHeight(isTall: false) == 164)
    }

    @Test func theFirstKeyboardIsCompactAndTheLastSizeComesBack() {
        let memory = memory()
        let shape = KeyboardShape(memory: memory)
        #expect(shape.size == .compact)
        shape.change(to: .full)
        #expect(KeyboardShape(memory: memory).size == .full)
        shape.change(to: .compact, isRemembered: false)
        #expect(shape.size == .compact && KeyboardShape(memory: memory).size == .full)
    }

    @Test(arguments: [
        (CGFloat(39), CGFloat(0), KeyboardSize.compact), (40, 0, .full), (10, 301, .full), (60, -400, .compact),
    ]) func aPulledBarSettles(distance: CGFloat, speed: CGFloat, size: KeyboardSize) {
        let shape = KeyboardShape(memory: memory())
        #expect(shape.pull(up: distance, speed: speed) == (distance != 39))
        #expect(shape.size == size)
    }

    @Test func fastTypingSeesWhatWasJustTyped() {
        var context = TypedContext()
        #expect(context.before("teh", at: 1) == "teh")
        context.applied(TextEdit(delete: 3, insert: "the "), reported: "teh", at: 1)
        #expect(context.before("teh", at: 1.05) == "the ")
        context.applied(TextEdit(insert: "c"), reported: "teh", at: 1.05)
        #expect(context.before("teh", at: 1.1) == "the c")
        #expect(context.before("the ca", at: 1.15) == "the ca")
        #expect(context.before("teh", at: 2) == "teh")
    }

    @Test func onlyWhatNoKeyCausedIsNews() {
        var context = TypedContext()
        #expect(!context.explains("Hi", at: 1))
        context.applied(TextEdit(insert: "a"), reported: "Hi. ", at: 1)
        #expect(context.explains("Hi. ", at: 1.1) && context.explains("Hi. a", at: 9))
        // Some apps show the current sentence only.
        #expect(context.explains("a", at: 1.1))
        #expect(!context.explains("Hi. ", at: 2) && !context.explains("", at: 1.1))
        context.forget()
        #expect(!context.explains("Hi. a", at: 1.1))
    }

    @Test func aPageOfTheAppIsFoundAgainFromItsAddress() {
        for page in [Destination.microphone, .language] {
            #expect(page.url.flatMap(Destination.init) == page)
        }
        #expect(Destination(URL(string: "onset://settings")!) == nil)
        #expect(Destination(URL(string: "https://dictation")!) == nil)
    }
}
