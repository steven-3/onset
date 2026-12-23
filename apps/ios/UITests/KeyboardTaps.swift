import XCTest

/// Taps the real keyboard in a simulator where no key is drawn: between two keys, between two rows
/// and below the space bar. Each of them has to type. `scripts/ios-keyboard-taps.sh`
/// switches the keyboard on and runs it.
nonisolated final class KeyboardTaps: XCTestCase {
    @MainActor private lazy var app = XCUIApplication()

    override func setUp() async throws { continueAfterFailure = false }

    @MainActor func testTapsBetweenTheKeysCount() throws {
        let field = openField()
        let g = key("g").frame, t = key("t").frame, space = key("Space").frame, a = key("a").frame
        // The frames meet in the gaps: a key is drawn 3 inside its sides, and 6.5 above its lower edge.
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
            tap(point)
            let typed = NSPredicate { [self] _, _ in text(of: field) != before }
            XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: typed, object: nil)], timeout: 3), .completed,
                           "nothing was typed \(place)")
        }
    }

    /// Correction across a space changes text that iOS has already handed to the app.
    @MainActor func testAMissedSpaceAndAStrayOneArePutRight() throws {
        let field = openField()
        let middles = Dictionary(uniqueKeysWithValues: "abehiklmortw ".map { letter -> (Character, CGPoint) in
            let frame = key(letter == " " ? "Space" : String(letter)).frame
            // A row listens from 4.5 above the drawn key, which is 43 high, and the last one is cut short.
            return (letter, CGPoint(x: frame.midX, y: frame.minY + 26))
        })
        func type(_ text: String, missing: [Int: CGFloat]) {
            for (index, letter) in text.enumerated() {
                let middle = middles[letter]!
                tap(CGPoint(x: middle.x, y: middle.y + (missing[index] ?? 0)))
            }
            let isRight = NSPredicate { [self] _, _ in self.text(of: field).lowercased().hasSuffix(text) }
            XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: isRight, object: nil)], timeout: 3), .completed,
                           "typed \"\(self.text(of: field))\" for \"\(text)\"")
        }
        // An empty field answers with its placeholder, so every check looks at the end.
        // The space before home was hit 40 too high, on a letter. The b of table 40 too low, on space.
        type("i will walk home ", missing: [11: -40])
        type("to the table ", missing: [9: 40])

        // A slow thumb on space types one, as on Apple’s keyboard.
        let before = text(of: field)
        tap(middles["a"]!)
        app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: middles[" "]!.x, dy: middles[" "]!.y)).press(forDuration: 0.35)
        let hasSpace = NSPredicate { [self] _, _ in text(of: field).count == before.count + 2 && text(of: field).hasSuffix(" ") }
        XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: hasSpace, object: nil)], timeout: 3), .completed)
    }

    @MainActor private func openField() -> XCUIElement {
        app.launchArguments = ["-stage", "setup-5"]
        app.launch()
        let field = app.textViews.firstMatch.exists ? app.textViews.firstMatch : app.textFields.firstMatch
        XCTAssert(field.waitForExistence(timeout: 20))
        field.tap()
        showOnsetLetters()
        return field
    }

    @MainActor private func tap(_ point: CGPoint) {
        app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: point.x, dy: point.y)).tap()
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
