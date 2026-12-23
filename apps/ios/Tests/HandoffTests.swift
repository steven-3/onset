import Foundation
import Testing
@testable import Onset

/// When the screen "Swipe back to your app" may go.
@MainActor @Suite(.serialized)
struct HandoffTests {
    let world = LinkWorld()

    @Test func cancellingInTheKeyboardLeavesNothingToSay() async {
        let app = world.launchApp()
        app.start(.handoff, mode: "casual")
        #expect(!app.isOver)
        await world.says("not this", in: app)
        await until("written") { world.written.contains("not this") }
        let keyboard = world.keyboard()
        #expect(keyboard.isActive && !app.isOver)
        keyboard.cancel()
        await until("cancelled") { !app.isActive }
        #expect(app.isOver)
    }

    @Test func itStaysUntilTheKeyboardHasTheWords() async {
        let app = world.launchApp()
        app.start(.handoff, mode: "casual")
        await world.says("bring a torch", in: app)
        await app.finish()
        #expect(!app.isOver, "the words are still on the way")
        let keyboard = world.keyboard()
        var text: String?
        keyboard.onFinish = { text = $0.text }
        await until("the keyboard has them") { text == "casual:bring a torch" }
        await until("and Onset knows") { app.isOver }
    }

    @Test func aProblemStaysOnScreen() async {
        world.microphone.openingFails = .microphoneDenied
        let app = world.launchApp()
        app.start(.handoff, mode: "casual")
        await until("it says so") { app.phase == .failed(.microphoneDenied) }
        #expect(!app.isOver)
    }
}
