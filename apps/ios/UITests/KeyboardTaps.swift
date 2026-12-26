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

    /// The bar says different things with and without Full Access, so our own keys tell which keyboard it is.
    @MainActor private func showOnsetLetters() {
        let full = key("Letters, full keyboard"), emoji = emojiKey
        for _ in 0..<4 where !emoji.exists && !full.waitForExistence(timeout: 5) { app.buttons["Next keyboard"].tap() }
        if full.waitForExistence(timeout: 5) { full.tap() }
        XCTAssert(emoji.waitForExistence(timeout: 5) && key("g").exists, "Onset’s letters did not come")
    }

    @MainActor private var emojiKey: XCUIElement {
        app.descendants(matching: .any).matching(identifier: "onset-emoji").firstMatch
    }

    /// A picture of the lower half, where `TEST_RUNNER_PICS` names a folder.
    @MainActor private func look(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["PICS"] else { return }
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(filePath: folder).appending(path: "\(name).png"))
    }

    @MainActor func testEmojiAndTheWayBack() throws {
        let field = openField()
        for letter in "hi" { key(String(letter)).tap() }
        look("letters")
        emojiKey.tap()
        let search = app.buttons["emoji-search"]
        XCTAssert(search.waitForExistence(timeout: 5), "the emoji did not come")
        look("emoji")
        let laugh = key("face with tears of joy")
        XCTAssert(laugh.waitForExistence(timeout: 5))
        laugh.tap()
        XCTAssertEqual(text(of: field), "Hi😂")
        // It has no skin tones, so a slow tap is a tap.
        laugh.press(forDuration: 0.8)
        XCTAssertEqual(text(of: field), "Hi😂😂")
        key("Delete").tap()

        let wave = "waving hand"
        app.buttons["Smileys & People"].tap()
        look("emoji-people")
        search.tap()
        XCTAssert(key("w").waitForExistence(timeout: 5))
        for letter in "waving" { key(String(letter)).tap() }
        let found = app.buttons[wave].firstMatch
        XCTAssert(found.waitForExistence(timeout: 5), "nothing was found")
        look("emoji-search")
        found.tap()
        XCTAssertEqual(text(of: field), "Hi😂👋")
        app.buttons["Close search"].tap()

        // Held, a hand offers its skin tones: the finger slides from the yellow one to the fourth.
        let thumb = key("thumbs up")
        XCTAssert(thumb.waitForExistence(timeout: 5))
        let from = thumb.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        from.press(forDuration: 0.8, thenDragTo: from.withOffset(CGVector(dx: 130, dy: 0)), withVelocity: .slow, thenHoldForDuration: 0.3)
        let toned = ["👍🏻", "👍🏼", "👍🏽", "👍🏾", "👍🏿"].map { "Hi😂👋" + $0 }
        let chosen = text(of: field)
        XCTAssert(toned.contains(chosen), chosen)

        key("Delete").tap()
        // Under the emoji used last it now stands in that tone. Held and let go on the spot, it keeps it.
        key("Letters").tap()
        XCTAssert(emojiKey.waitForExistence(timeout: 5))
        emojiKey.tap()
        XCTAssert(thumb.waitForExistence(timeout: 5))
        thumb.press(forDuration: 0.8)
        XCTAssertEqual(text(of: field), chosen)
        key("Delete").tap()
        XCTAssertEqual(text(of: field), "Hi😂👋")
        key("Letters").tap()
        XCTAssert(key("g").waitForExistence(timeout: 5))
        look("letters-again")
    }

    /// Every group comes, and scrolling through them stays inside what a keyboard may use.
    @MainActor func testEveryEmojiGroup() throws {
        _ = openField()
        emojiKey.tap()
        XCTAssert(app.buttons["emoji-search"].waitForExistence(timeout: 5), "a message stands where the search belongs")
        let first = ["grinning face", "monkey face", "grapes", "jack-o-lantern", "globe showing europe-africa", "glasses", "atm sign", "chequered flag"]
        let groups = ["Smileys & People", "Animals & Nature", "Food & Drink", "Activity", "Travel & Places", "Objects", "Symbols", "Flags"]
        for (group, emoji) in zip(groups, first) {
            app.buttons[group].tap()
            let cell = key(emoji)
            XCTAssert(cell.waitForExistence(timeout: 3), "not on the first page of \(group): \(emoji)")
            look("emoji-\(group)")
            let from = app.buttons["Objects"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: -2.5))
            for _ in 0..<4 { from.press(forDuration: 0.01, thenDragTo: from.withOffset(CGVector(dx: -250, dy: 0)), withVelocity: .fast, thenHoldForDuration: 0) }
        }
    }

    @MainActor func testTheEmojiLyingDown() throws {
        _ = openField()
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        XCTAssert(emojiKey.waitForExistence(timeout: 5))
        emojiKey.tap()
        let laugh = key("face with tears of joy")
        XCTAssert(laugh.waitForExistence(timeout: 5) && laugh.isHittable)
        look("emoji-lying")
    }

    /// Up to every key, back down with the button in the bar.
    @MainActor func testTheCompactSizeIsInTheBar() throws {
        _ = openField()
        key("a").tap(); key("Delete").tap()
        let compact = app.buttons["compact"]
        XCTAssert(compact.waitForExistence(timeout: 12), "no button for the compact size")
        look("compact-button")
        compact.tap()
        XCTAssert(key("Letters, full keyboard").waitForExistence(timeout: 5))
        look("compact")
    }

    /// The bar is dragged down from a suggestion or from the mode. That is no tap on them.
    @MainActor func testDraggingTheBarChoosesNothing() throws {
        let field = openField()
        for letter in "see" { key(String(letter)).tap() }
        let typed = app.buttons.matching(NSPredicate(format: "label BEGINSWITH '“'")).firstMatch
        let small = key("Letters, full keyboard")
        for (start, speed) in [(typed, 60), (typed, 900), (app.buttons["mode"].firstMatch, 60)] as [(XCUIElement, CGFloat)] {
            XCTAssert(start.waitForExistence(timeout: 5))
            let from = start.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
            from.press(forDuration: 0.02, thenDragTo: from.withOffset(CGVector(dx: 0, dy: 50)), withVelocity: .init(speed), thenHoldForDuration: 0)
            XCTAssert(small.waitForExistence(timeout: 5), "the keyboard did not get small")
            XCTAssertEqual(text(of: field), "See")
            XCTAssert(!app.buttons["Prompt"].exists, "the modes opened")
            small.tap()
            // The words come back with the next letter.
            key("Delete").tap(); key("e").tap()
        }
        XCTAssert(typed.waitForExistence(timeout: 5))
        typed.tap()
        let chosen = NSPredicate { [self] _, _ in text(of: field) == "See " }
        XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: chosen, object: nil)], timeout: 3), .completed)
    }

    @MainActor func testHeldKeysDoWhatApplesDo() throws {
        let field = openField()
        for letter in "one" { key(String(letter)).tap() }
        key("Space").tap()
        for letter in "two" { key(String(letter)).tap() }
        XCTAssertEqual(text(of: field), "One two")
        // The cursor goes back by a word, on the space bar.
        let space = key("Space").coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        space.press(forDuration: 0.6, thenDragTo: space.withOffset(CGVector(dx: -21, dy: 0)), withVelocity: .slow, thenHoldForDuration: 0.2)
        key("Return").tap()
        XCTAssertEqual(text(of: field), "One\n two")
        space.press(forDuration: 0.6, thenDragTo: space.withOffset(CGVector(dx: 0, dy: -20)), withVelocity: .slow, thenHoldForDuration: 0.2)
        // Up a line, so the letters land there. Held, Delete takes all of them.
        for letter in "abc" { key(String(letter)).tap() }
        XCTAssertEqual(text(of: field).lowercased(), "abcone\n two")
        key("Delete").press(forDuration: 1.2)
        XCTAssertEqual(text(of: field), "One\n two")
    }
}
