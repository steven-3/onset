import Foundation
import Testing
@testable import Onset

/// When the screen "Swipe back to your app" may go.
@MainActor @Suite(.serialized)
struct HandoffTests {
    let world = LinkWorld()

    @Test func aProblemStaysOnScreen() async {
        world.microphone.openingFails = .microphoneDenied
        let app = world.launchApp()
        app.start(.handoff, mode: "casual")
        await until("it says so") { app.phase == .failed(.microphoneDenied) }
        #expect(!app.isOver)
    }
}
