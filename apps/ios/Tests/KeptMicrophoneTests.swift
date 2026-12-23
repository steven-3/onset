#if os(macOS)
import AppKit
import Testing
@testable import Onset

/// The page from one keyboard to the next, with a real web view.
@MainActor
@Suite(.serialized)
struct KeptMicrophoneTests {
    private let window = NSWindow(
        contentRect: .init(x: 0, y: 0, width: 9, height: 9), styleMask: .borderless,
        backing: .buffered, defer: true)
    private let shelf = KeptMicrophone.Shelf()

    init() { window.isReleasedWhenClosed = false }

    /// iOS shows a keyboard: a new view in a window.
    private func keyboard(staying: Duration = .seconds(60)) async throws -> (KeptMicrophone, NSView) {
        let host = NSView(frame: .init(x: 0, y: 0, width: 9, height: 9))
        window.contentView?.addSubview(host)
        let page = KeptMicrophone(shelf: shelf, staying: staying) { true }
        await page.prepare(in: host)
        #expect(page.microphone?.isReady == true)
        return (page, host)
    }

    @Test func theNextKeyboardFindsThePageReady() async throws {
        let (first, host) = try await keyboard()
        let microphone = try #require(first.microphone)
        try await microphone.run("window.isTheSame = true")
        first.putAway()
        host.removeFromSuperview()
        #expect(first.microphone == nil && microphone.view.window == nil)

        let (second, view) = try await keyboard()
        #expect(second.microphone === microphone && microphone.view.superview === view)
        #expect(try await microphone.run("return window.isTheSame") as? Bool == true)
        try await microphone.pretend()
        for try await piece in try await second.open().start() where !piece.isEmpty { break }
        #expect(microphone.opening.page == .ready)
        await microphone.stop()
    }

    @Test func twoKeyboardsAtOnceHaveAPageEachAndOneIsKept() async throws {
        weak var gone: WebMicrophone?
        let last: KeptMicrophone
        do {
            let (first, _) = try await keyboard()
            (last, _) = try await keyboard()
            gone = first.microphone
            #expect(first.microphone !== last.microphone)
            first.putAway()
        }
        await until { gone == nil }
        #expect(gone == nil)
        let microphone = last.microphone
        last.putAway()
        #expect(try await keyboard().0.microphone === microphone)
    }

    @Test func aMemoryWarningOnScreenLeavesAReadyPage() async throws {
        let (page, _) = try await keyboard()
        let microphone = try #require(page.microphone)
        page.runLow()
        #expect(page.microphone === microphone && microphone.isReady && microphone.view.window != nil)
        #expect(shelf.warnings == 1)
    }

    @Test func aMemoryWarningLetsGoOfAPageNobodyShows() async throws {
        weak var gone: WebMicrophone?
        do {
            let (page, _) = try await keyboard()
            gone = page.microphone
            page.putAway()
            page.runLow()
        }
        await until { gone == nil }
        #expect(gone == nil)
    }

    @Test func aPageDoesNotWaitForEver() async throws {
        weak var gone: WebMicrophone?
        do {
            let (page, _) = try await keyboard(staying: .milliseconds(100))
            gone = page.microphone
            page.putAway()
        }
        #expect(gone != nil)
        await until { gone == nil }
        #expect(gone == nil)
    }

    /// Nobody needs it before the keyboard is back, and then it is loaded.
    @Test func aPageThatEndsOffScreenIsLoadedWhenTheKeyboardIsBack() async throws {
        let (first, _) = try await keyboard()
        let microphone = try #require(first.microphone)
        first.putAway()
        try microphone.endPage()
        await until { microphone.endings == 1 }
        try await Task.sleep(for: .milliseconds(150))
        #expect(!microphone.isReady)
        let (second, _) = try await keyboard()
        #expect(second.microphone === microphone)
    }

    private func until(_ condition: () -> Bool) async {
        for _ in 0..<300 where !condition() { try? await Task.sleep(for: .milliseconds(10)) }
    }
}
#endif
