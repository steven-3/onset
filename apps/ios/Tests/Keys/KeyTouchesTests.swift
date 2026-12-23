import CoreGraphics
import Testing
@testable import Onset

/// Fingers on the keys, with the clock in the test’s hands.
@Suite struct KeyTouchesTests {
    private final class Hands {
        let touches: KeyTouches
        var events: [KeyEvent] = []
        var clicks: Int { presses.count { $0.click != nil } }
        var presses: [KeyPress] = []
        var lists = 0
        var now = 0.0

        init(_ layer: KeyLayer = .letters) {
            touches = KeyTouches(layer, in: .init(size: CGSize(width: 402, height: KeyRows(layer, isLandscape: false).touchHeight + 60)))
            touches.onEvent = { [weak self] in self?.events.append($0) }
            touches.onPress = { [weak self] in self?.presses.append($0) }
            touches.onKeyboardList = { [weak self] in self?.lists += 1 }
        }

        func middle(_ kind: KeyKind) -> CGPoint {
            let frame = touches.layout.keys[touches.layout.index(of: kind)!].frame
            return CGPoint(x: frame.midX, y: frame.midY)
        }
        func down(_ kind: KeyKind, finger: Int = 1) { touches.began(finger, at: middle(kind), time: now) }
        func move(to point: CGPoint, finger: Int = 1) { touches.moved(finger, to: point, time: now) }
        func up(_ point: CGPoint, finger: Int = 1) { touches.ended(finger, at: point, time: now) }
        func up(_ kind: KeyKind, finger: Int = 1) { up(middle(kind), finger: finger) }
        func tap(_ kind: KeyKind) { let point = middle(kind); touches.began(1, at: point, time: now); now += 0.06; up(point); now += 0.1 }
        /// Lets time pass, ringing every alarm on the way.
        func wait(_ seconds: Double) {
            let end = now + seconds
            while let next = touches.nextDeadline, next <= end { now = max(now, next); touches.tick(now) }
            now = end
        }
        /// The path from key to key in steps a finger would make.
        func swipe(_ word: String) {
            let stops = word.map { middle(.character(String($0))) }
            touches.began(1, at: stops[0], time: now)
            for (from, to) in zip(stops, stops.dropFirst()) {
                for step in 1...8 {
                    now += 0.016
                    let part = CGFloat(step) / 8
                    move(to: CGPoint(x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part))
                }
            }
            up(stops.last!)
        }
        var typed: String { events.reduce(into: "") { if case .character(let text, _) = $1 { $0 += text } } }
    }

    private func letter(_ text: String) -> KeyKind { .character(text) }

    /// Six places in one report, as from a busy phone. All of them are the path, one of them is a guess.
    @Test func placesReportedTogetherAllCountAndMakeOneGuess() {
        let hands = Hands()
        hands.down(letter("h"))
        let start = hands.middle(letter("h"))
        for step in 1...6 {
            hands.touches.moved(1, to: CGPoint(x: start.x - CGFloat(step) * 20, y: start.y),
                                time: Double(step) * 0.1, isLatest: step == 6)
        }
        #expect(hands.touches.path.count == 7)
        #expect(hands.events.count == 1)
    }

    @Test func aLetterIsTypedWhenTheFingerLifts() {
        let hands = Hands()
        hands.down(letter("g"))
        #expect(hands.events.isEmpty && hands.clicks == 1)
        #expect(hands.touches.look.popover == hands.touches.layout.index(of: letter("g")))
        hands.up(letter("g"))
        #expect(hands.typed == "g")
        #expect(hands.touches.look == KeyLook())
    }

    @Test func aSecondFingerTypesTheFirstLetterAtOnce() {
        let hands = Hands()
        hands.down(letter("t"), finger: 1)
        hands.down(letter("h"), finger: 2)
        #expect(hands.typed == "t")
        hands.up(letter("h"), finger: 2)
        hands.up(letter("t"), finger: 1)
        #expect(hands.typed == "th")
    }

    @Test func spaceKeepsItsPlaceBetweenOverlappingLetters() {
        let hands = Hands()
        hands.down(letter("a"), finger: 1)
        hands.down(.space, finger: 2)
        hands.down(letter("b"), finger: 3)
        hands.up(letter("a"), finger: 1); hands.up(letter("b"), finger: 3); hands.up(.space, finger: 2)
        let order = hands.events.map { if case .character(let text, _) = $0 { text } else { $0 == .space ? " " : "?" } }
        #expect(order.joined() == "a b")
    }

    @Test func returnIsTypedBeforeTheKeysChange() {
        for (layer, other) in [(KeyLayer.letters, KeyLayer.numbers), (.numbers, .letters), (.symbols, .numbers)] {
            let hands = Hands(layer)
            let lift = hands.middle(.returnKey)
            hands.down(.returnKey, finger: 1)
            hands.now += 0.06
            hands.down(.layer(other), finger: 2)
            #expect(hands.events == [.returnKey, .show(other)])
            hands.move(to: CGPoint(x: lift.x - 200, y: lift.y), finger: 1)
            hands.up(lift, finger: 1)
            hands.up(.layer(layer), finger: 2)
            #expect(hands.events == [.returnKey, .show(other)] && hands.touches.look == KeyLook())
        }
    }

    /// The app asks for numbers, the bar is pulled down, or a globe comes while a finger is on a key.
    @Test func aKeyHeldWhileOtherKeysComeDoesNothingMore() {
        let kinds: [KeyKind] = [.returnKey, .space, .delete, .emoji, letter("m"), letter("e")]
        let changes: [(KeyTouches) -> Void] = [
            { $0.show(.numbers) }, { $0.show(.compact) }, { $0.place.showsGlobe = true },
        ]
        for kind in kinds {
            for change in changes {
                let hands = Hands()
                let start = hands.middle(kind)
                hands.down(kind)
                hands.events = []
                change(hands.touches)
                #expect(hands.touches.look == KeyLook())
                hands.wait(3)
                hands.move(to: CGPoint(x: start.x + 60, y: start.y - 60))
                hands.up(start)
                #expect(hands.events.isEmpty && hands.lists == 0, "\(kind)")
            }
        }
    }

    @Test func aSwipeIsDroppedWhenOtherKeysCome() {
        let hands = Hands()
        hands.down(letter("a")); hands.move(to: hands.middle(letter("g")))
        #expect(hands.touches.look.isSwiping)
        hands.touches.show(.numbers)
        #expect(hands.events.last == .swipe([], isFinal: true) && !hands.touches.look.isSwiping)
        let all = hands.events.count
        hands.up(letter("5"))
        #expect(hands.events.count == all)
    }

    @Test func aSecondFingerEndsTheSwipeOfTheFirst() {
        let hands = Hands()
        hands.down(letter("a"), finger: 1); hands.move(to: hands.middle(letter("g")), finger: 1)
        hands.down(letter("p"), finger: 2)
        #expect(!hands.touches.look.isSwiping)
        guard case .swipe(_, true) = hands.events.last else { Issue.record("no word"); return }
    }

    @Test func aFingerThatIsDoneLeavesTheKeyOfTheNextOneAlone() {
        let hands = Hands()
        hands.down(letter("l"), finger: 1); hands.down(letter("l"), finger: 2)
        hands.up(letter("l"), finger: 1)
        let l = hands.touches.layout.index(of: letter("l"))!
        #expect(hands.touches.look.pressed == [l] && hands.touches.look.popover == l)
        hands.up(letter("l"), finger: 2)
        #expect(hands.typed == "ll" && hands.touches.look == KeyLook())
    }

    @Test func aTouchNamesTheLettersAroundIt() throws {
        let hands = Hands()
        hands.tap(letter("g"))
        guard case .character(_, let candidates) = try #require(hands.events.first) else { return }
        #expect(candidates["g"] == 1)
        #expect(try #require(candidates["f"]) < 0.05 && candidates["p"] == nil)
    }

    @Test func aLikelyLetterReachesALittleIntoItsNeighbour() {
        let hands = Hands()
        let r = hands.middle(letter("r")), t = hands.middle(letter("t"))
        let justInR = CGPoint(x: (r.x + t.x) / 2 - 2, y: r.y), wellInR = CGPoint(x: r.x + 5, y: r.y)
        func press(_ point: CGPoint) -> String {
            hands.events = []
            hands.touches.began(1, at: point, time: hands.now); hands.up(point)
            return hands.typed
        }
        #expect(press(justInR) == "r")
        hands.touches.nextLetters = (0..<26).map { $0 == 19 ? 0.9 : 0.004 }
        #expect(press(justInR) == "t")
        #expect(press(wellInR) == "r", "the middle of a key always types that key")
    }

    @Test func holdingShowsAccentsAndSlidingChooses() throws {
        let hands = Hands()
        hands.down(letter("e"))
        hands.wait(0.5)
        let options = try #require(hands.touches.look.options)
        #expect(options.items.joined() == "ëéeèêěẽēėę" && options.items[options.chosen] == "e")
        #expect(hands.events.isEmpty)
        let è = options.cell(3)
        hands.move(to: CGPoint(x: è.midX, y: hands.middle(letter("e")).y - 30))
        hands.up(CGPoint(x: è.midX, y: è.midY))
        #expect(hands.typed == "è")
        #expect(hands.touches.look.options == nil)
    }

    /// Where Apple’s rows stand: left edge and width, in points.
    @Test(arguments: [("r", CGFloat(113), CGFloat(95)), ("s", 53.67, 245), ("g", 172.33, 132.33), ("l", 217.67, 170), ("o", 0, 402),
                      ("i", 7, 395), ("e", 7, 395)])
    func theAccentsStandWhereApplesDo(_ text: String, x: CGFloat, width: CGFloat) throws {
        let hands = Hands()
        hands.down(letter(text))
        hands.wait(0.5)
        let options = try #require(hands.touches.look.options), key = hands.touches.layout.keys[hands.touches.layout.index(of: letter(text))!]
        #expect(abs(options.frame.minX - x) < 0.34 && abs(options.frame.width - width) < 0.4, "\(options.frame)")
        #expect(options.frame.maxY == key.frame.minY - 3)
        #expect(options.items[options.chosen] == text)
    }

    @Test func aHasTwoRowsAndTheFingerGoesUpToTheSecond() throws {
        let hands = Hands()
        hands.down(letter("a"))
        hands.wait(0.5)
        let options = try #require(hands.touches.look.options)
        #expect(options.items.joined() == "aàáâäǎæãåāăą" && options.columns == 6)
        #expect(options.cell(6).maxY < options.cell(0).minY && options.frame.minY >= 0)
        let å = options.cell(8)
        hands.up(CGPoint(x: å.midX, y: å.midY))
        #expect(hands.events.isEmpty == false && hands.typed == "a", "a lift without a move keeps the choice")
        hands.down(letter("a")); hands.wait(0.5)
        hands.move(to: CGPoint(x: å.midX, y: å.midY)); hands.up(CGPoint(x: å.midX, y: å.midY))
        #expect(hands.typed == "aå")
    }

    @Test func capitalsHaveAccentsToo() throws {
        let hands = Hands()
        hands.touches.isCapsLocked = true
        hands.down(letter("i")); hands.wait(0.5)
        // No second I from ı.
        #expect(try #require(hands.touches.look.options).items.joined() == "ĮĪĨÏÍÌIÎǏ")
        hands.up(letter("i"))
        hands.down(letter("s")); hands.wait(0.5)
        #expect(try #require(hands.touches.look.options).items.joined() == "SŞȘŚŠ")
    }

    @Test func deleteStartsAtOnceThenRepeatsThenTakesWords() {
        let hands = Hands()
        hands.down(.delete)
        #expect(hands.events == [.deleteCharacter])
        hands.wait(0.49)
        #expect(hands.events.count == 1)
        // Apple’s: 21 characters in 2.45 seconds, then two words every 0.35 seconds.
        hands.wait(1.955)
        #expect(hands.events == Array(repeating: .deleteCharacter, count: 21))
        hands.wait(1.12)
        #expect(hands.events.dropFirst(21) == Array(repeating: .deleteWord, count: 8)[...])
        #expect(hands.presses == [.delete] + Array(repeating: .deleteAgain, count: 20) + Array(repeating: .deleteWords, count: 4))
        hands.up(.delete)
        let all = hands.events.count
        hands.wait(1)
        #expect(hands.events.count == all)
    }

    @Test func holdingSpaceMovesTheCursorAndTypesNothing() {
        let hands = Hands()
        hands.down(.space)
        hands.wait(0.31)
        #expect(!hands.touches.look.isMovingCursor)
        hands.wait(0.04)
        #expect(hands.touches.look.isMovingCursor && hands.presses == [.space, .cursor])
        let start = hands.middle(.space)
        hands.move(to: CGPoint(x: start.x + 30, y: start.y))
        hands.move(to: start)
        hands.up(start)
        let moved = hands.events.reduce(0) { if case .moveCursor(let by) = $1 { $0 + by } else { $0 } }
        #expect(moved == 0 && hands.events.first == .moveCursor(by: 6) && !hands.events.contains(.space))
        #expect(!hands.touches.look.isMovingCursor)
    }

    @Test func theCursorGoesUpAndDownToo() {
        let hands = Hands()
        let start = hands.middle(.space)
        hands.down(.space)
        hands.wait(0.4)
        hands.move(to: CGPoint(x: start.x + 4, y: start.y - 40))
        hands.move(to: CGPoint(x: start.x + 4, y: start.y - 10))
        hands.up(CGPoint(x: start.x + 4, y: start.y - 10))
        #expect(hands.events == [.moveLines(-2), .moveLines(1)])
    }

    @Test func eachKeySoundsAndFeelsLikeItsKind() {
        for (kind, press) in [(letter("g"), KeyPress.character), (.space, .space), (.returnKey, .returnKey), (.delete, .delete),
                              (.shift, .other), (.layer(.numbers), .other), (.emoji, .other)] {
            let hands = Hands(), point = hands.middle(kind)
            hands.down(kind)
            // With the finger, not after it.
            #expect(hands.presses == [press])
            hands.up(point)
            #expect(hands.presses.count == 1)
        }
        #expect([KeyPress.character, .space, .delete, .cursor].map(\.click) == [.letter, .modifier, .delete, nil])
        for feel in KeyFeel.allCases {
            for press in KeyPress.allCases { #expect((0.2...1).contains(feel.tap(for: press).strength)) }
        }
    }

    @Test func theRowOfAccentsIsFelt() throws {
        let hands = Hands()
        hands.down(letter("e")); hands.wait(0.4)
        let options = try #require(hands.touches.look.options)
        #expect(hands.presses == [.character, .accent])
        let next = options.cell(options.chosen == 0 ? 1 : options.chosen - 1)
        for _ in 0..<3 { hands.move(to: CGPoint(x: next.midX, y: next.midY)) }
        #expect(hands.presses == [.character, .accent, .accent])
    }

    @Test func aReturnAfterDigitsGoesBackToTheLetters() {
        let hands = Hands(.numbers)
        hands.tap(letter("1")); hands.tap(.returnKey)
        #expect(hands.events.suffix(2) == [.returnKey, .show(.letters)])
        let other = Hands(.numbers)
        other.tap(.returnKey)
        #expect(other.events == [.returnKey])
    }

    @Test func shiftLocksWhenItIsTappedTwiceButNotWithALetterBetween() {
        let hands = Hands()
        hands.tap(.shift); hands.now += 0.1; hands.tap(.shift)
        #expect(hands.touches.isCapsLocked)
        let slow = Hands()
        slow.tap(.shift); slow.now += 0.35; slow.tap(.shift)
        #expect(!slow.touches.isCapsLocked && !slow.touches.isShifted)
        let other = Hands()
        other.tap(.shift); other.tap(letter("a")); other.tap(.shift)
        #expect(!other.touches.isCapsLocked && other.touches.isShifted)
    }

    @Test func shiftMakesOneCapitalAndADoubleTapKeepsIt() {
        let hands = Hands()
        hands.tap(.shift)
        #expect(hands.events == [.shift(isOn: true, isLocked: false)])
        hands.tap(letter("a")); hands.tap(letter("b"))
        #expect(hands.typed == "Ab")

        hands.now += 1
        hands.tap(.shift); hands.tap(.shift)
        #expect(hands.touches.isCapsLocked)
        hands.tap(letter("c")); hands.tap(letter("d"))
        #expect(hands.typed == "AbCD")
        hands.tap(.shift)
        hands.tap(letter("e"))
        #expect(hands.typed == "AbCDe")
    }

    @Test func holdingShiftMakesCapitalsUntilItIsLetGo() {
        let hands = Hands()
        hands.down(.shift, finger: 1)
        hands.down(letter("a"), finger: 2); hands.up(letter("a"), finger: 2)
        hands.down(letter("b"), finger: 2); hands.up(letter("b"), finger: 2)
        hands.up(.shift, finger: 1)
        hands.tap(letter("c"))
        #expect(hands.typed == "ABc")
    }

    @Test func slidingFrom123TypesOneSymbolAndGoesBack() {
        let hands = Hands()
        hands.down(.layer(.numbers))
        #expect(hands.touches.layout.layer == .numbers)
        let five = hands.middle(letter("5"))
        hands.move(to: five)
        hands.up(five)
        #expect(hands.typed == "5" && hands.touches.layout.layer == .letters)

        hands.down(.layer(.numbers)); hands.up(.layer(.letters))
        #expect(hands.touches.layout.layer == .numbers, "a plain tap stays on the numbers")
    }

    @Test func spaceAfterASymbolGoesBackToTheLetters() {
        let hands = Hands(.numbers)
        hands.tap(.space)
        #expect(hands.touches.layout.layer == .numbers)
        hands.tap(letter("!")); hands.tap(.space)
        #expect(hands.touches.layout.layer == .letters && hands.events.last == .show(.letters))
    }

    @Test func compactAsksForTheOtherKeysAndDoesNotDrawThemItself() {
        let hands = Hands(.compact)
        hands.tap(.layer(.numbers)); hands.tap(.resize(.full))
        #expect(hands.events == [.show(.numbers), .resize(.full)])
        #expect(hands.touches.layout.layer == .compact)
    }

    @Test func holdingTheEmojiKeyOpensTheKeyboardList() {
        let hands = Hands()
        hands.down(.emoji); hands.wait(0.6); hands.up(.emoji)
        #expect(hands.lists == 1 && hands.events.isEmpty)
        hands.tap(.emoji)
        #expect(hands.events == [.emoji])
    }

    @Test func aFingerThatTravelsIsASwipe() throws {
        let hands = Hands()
        hands.swipe("hello")
        #expect(hands.typed.isEmpty)
        guard case .swipe(let path, true) = try #require(hands.events.last) else { Issue.record("no swipe"); return }
        #expect(hands.events.count > 2, "guesses are asked for on the way")
        let start = KeyGrid.centre(of: 7), end = KeyGrid.centre(of: 14)
        #expect(hypot(path[0].x - start.x, path[0].y - start.y) < 0.01)
        #expect(hypot(path.last!.x - end.x, path.last!.y - end.y) < 0.01)
        #expect(zip(path, path.dropFirst()).allSatisfy { $0.time <= $1.time })
        #expect(!hands.touches.look.isSwiping)
    }

    @Test func aTapThatSlipsIsStillThatLetter() {
        let hands = Hands()
        hands.down(letter("k"))
        let k = hands.middle(letter("k"))
        hands.move(to: CGPoint(x: k.x + 14, y: k.y + 6))
        hands.up(CGPoint(x: k.x + 15, y: k.y + 6))
        #expect(hands.typed == "k")
    }

    @Test func aSwipeMayPassOverTheBarButNotStartThere() {
        let hands = Hands()
        hands.touches.began(1, at: CGPoint(x: 200, y: 20), time: 0)
        hands.move(to: CGPoint(x: 200, y: 120)); hands.up(CGPoint(x: 200, y: 120))
        #expect(hands.events.isEmpty)
        hands.down(letter("w"))
        for y in stride(from: 70.0, to: 10, by: -10) { hands.now += 0.016; hands.move(to: CGPoint(x: 80, y: y)) }
        hands.up(letter("e"))
        #expect(hands.events.last.map { if case .swipe(_, true) = $0 { true } else { false } } == true)
    }

    @Test func withoutSwipingTheFingerTakesThePressAlong() {
        let hands = Hands()
        hands.touches.allowsSwiping = false
        hands.down(letter("a")); hands.move(to: hands.middle(letter("d"))); hands.up(letter("d"))
        #expect(hands.typed == "d")
    }

    @Test func aCancelledTouchTypesNothing() {
        let hands = Hands()
        hands.down(letter("a")); hands.touches.cancelled(1)
        #expect(hands.events.isEmpty && hands.touches.look == KeyLook() && hands.touches.nextDeadline == nil)
        hands.down(letter("e")); hands.wait(0.5); hands.touches.cancelled(1)
        #expect(hands.events.isEmpty && hands.touches.look == KeyLook(), "the accents go too")
    }
}
