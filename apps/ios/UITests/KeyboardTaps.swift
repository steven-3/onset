import XCTest

/// Taps the real keyboard in a simulator where no key is drawn: between two keys, between two rows
/// and below the space bar. Each of them has to type. `scripts/ios-keyboard-taps.sh`
/// switches the keyboard on and runs it.
nonisolated final class KeyboardTaps: XCTestCase {
    @MainActor private lazy var app = XCUIApplication()

    override func setUp() async throws { continueAfterFailure = false }

    @MainActor func testTapsBetweenTheKeysCount() throws {
        app.launchArguments = ["-stage", "setup-5"]
        app.launch()
        let field = app.textViews.firstMatch.exists ? app.textViews.firstMatch : app.textFields.firstMatch
        XCTAssert(field.waitForExistence(timeout: 20))
        field.tap()
        showOnsetLetters()

        let g = key("g").frame, t = key("t").frame, space = key("Space").frame, a = key("a").frame
        // The frames meet in the gaps: a key is drawn 3 inside its sides, and 9 above its lower edge.
        let taps: [(String, CGPoint)] = [
            ("in the middle of g", CGPoint(x: g.midX, y: g.midY)),
            ("between g and h", CGPoint(x: g.maxX - 1, y: g.midY)),
            ("between the rows of t and g", CGPoint(x: t.midX, y: t.maxY - 4)),
            ("between g and the row below", CGPoint(x: g.midX, y: g.maxY - 4)),
            ("left of a", CGPoint(x: 4, y: a.midY)),
            ("left of q", CGPoint(x: 2, y: t.midY)),
            ("at the lower end of space", CGPoint(x: space.midX, y: space.maxY - 1)),
        ]
        for (place, point) in taps {
            let before = text(of: field)
            app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: point.x, dy: point.y)).tap()
            let typed = NSPredicate { [self] _, _ in text(of: field) != before }
            XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: typed, object: nil)], timeout: 3), .completed,
                           "nothing was typed \(place)")
        }
    }

    @MainActor private func text(of field: XCUIElement) -> String { field.value as? String ?? "" }

    /// Keys are named by the letter on them, which is a capital at the start of a sentence.
    @MainActor private func key(_ name: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label ==[c] %@ AND elementType IN %@", name, [
            XCUIElement.ElementType.key.rawValue, XCUIElement.ElementType.button.rawValue,
        ])).firstMatch
    }

    /// The bar says different things with and without Full Access, so our own size key tells which keyboard it is.
    @MainActor private func showOnsetLetters() {
        let full = key("Letters, full keyboard"), compact = key("Compact keyboard")
        for _ in 0..<4 where !compact.exists && !full.waitForExistence(timeout: 5) { app.buttons["Next keyboard"].tap() }
        if full.waitForExistence(timeout: 5) { full.tap() }
        XCTAssert(compact.waitForExistence(timeout: 5) && key("g").exists, "Onset’s letters did not come")
    }
}
