import CoreGraphics
import Testing
@testable import Onset

/// Corrections that look past the edge of one word, typed through the real keys.
@Suite struct PhraseTests {
    /// Taps each key in its middle, or where `misses` says for the tap with that number.
    private func type(_ text: String, on typist: Typist, misses: [Int: CGPoint] = [:]) {
        for (index, key) in text.enumerated() { typist.tap(key, missing: misses[index] ?? .zero) }
    }

    /// The thumb was too high for space and hit v, c or b.
    @Test func aMissedSpaceIsPutBackBetweenTwoWords() {
        for (sentence, high) in [("i will walk home ", [6]), ("bring some milk and bread ", [15, 19])] {
            let typist = Typist()
            type(sentence, on: typist, misses: Dictionary(uniqueKeysWithValues: high.map { ($0, CGPoint(x: 0, y: -40)) }))
            #expect(typist.text.lowercased() == sentence)
        }
    }

    /// The thumb was too low for b and hit space.
    @Test func aStraySpaceInAWordBecomesItsLetter() {
        let typist = Typist()
        type("the table is ", on: typist, misses: [6: CGPoint(x: 0, y: 40)])
        #expect(typist.text == "the table is ")
    }

    @Test func theNextWordTellsWhatTheOneBeforeWas() {
        let typist = Typist()
        // o and i, hit between the two.
        type("i will pit it on the table ", on: typist)
        #expect(typist.text.lowercased() == "i will pit it on the table ", "a word typed in the middle of its keys stays")
        typist.clear()
        type("she is on ", on: typist)
        let before = typist.text
        type("the way ", on: typist)
        #expect(typist.text == before + "the way ")
    }

    @Test func deleteBringsBackWhatWasTypedAcrossTheSpace() {
        let typist = Typist()
        type("the table ", on: typist, misses: [6: CGPoint(x: 0, y: 40)])
        #expect(typist.text == "the table ")
        typist.tap("⌫")
        #expect(typist.text == "the ta le")
        typist.tap(" ")
        #expect(typist.text == "the ta le ", "and it stays that way")
    }

    @Test func theBarShowsWhatSpaceWillDoAcrossTheSpace() throws {
        let typist = Typist()
        type("the table", on: typist, misses: [6: CGPoint(x: 0, y: 40)])
        let next = try #require(typist.desk.engine.suggestions.first { $0.isNext })
        #expect(next.text == "table" && typist.desk.engine.suggestions.first?.text == "ta le")
        typist.desk.choose("table")
        #expect(typist.text == "the table ")
        typist.clear()
        type("the table", on: typist, misses: [6: CGPoint(x: 0, y: 40)])
        typist.desk.choose("ta le")
        #expect(typist.text == "the ta le ")
    }

    @Test func wordsOfTheVocabularyAreNeverTakenApartOrJoined() {
        let typist = Typist(vocabulary: ["Overcast", "Vanta"])
        type("we use vanta and overcast ", on: typist)
        #expect(typist.text == "we use Vanta and Overcast ")
    }

    @Test func aFieldWithoutCorrectionKeepsEveryTap() {
        let typist = Typist()
        typist.desk.engine.rules = FieldRules(capitals: .none, corrects: false)
        type("walk home ", on: typist, misses: [4: CGPoint(x: 0, y: -40)])
        #expect(!typist.text.contains("walk home") && typist.text.count == 10)
    }

    // MARK: How the thumbs miss

    @Test func aHandThatSitsLowIsLearnedInNumbersOnly() {
        let typist = Typist(), sentence = "this is the way people write to each other when they have some time "
        #expect(typist.touches.thumbs.miss(in: 2) == .zero)
        for _ in 0..<6 {
            typist.clear()
            for key in sentence { typist.tap(key, missing: CGPoint(x: 3, y: 9)) }
        }
        let miss = typist.touches.thumbs.miss(in: 2)
        #expect(miss.width > 2 && miss.width < 3.5 && miss.height > 6 && miss.height < 8.5, "a row listens 1 lower than it is drawn: \(miss)")
        #expect(typist.touches.thumbs.numbers.count == 24)
        #expect(ThumbMiss(typist.touches.thumbs.numbers) == typist.touches.thumbs)
    }

    /// Whatever it learned, and whatever is likely, the middle of a key is that key.
    @Test func whatIsLearnedNeverTakesTheMiddleOfAKeyAway() {
        for miss in [CGSize(width: 30, height: 38), CGSize(width: -30, height: -38), CGSize(width: 30, height: -38)] {
            var thumbs = ThumbMiss()
            for _ in 0..<2000 { for area in 0..<8 { thumbs.learn(miss, in: area) } }
            for likely in 0..<26 {
                let typist = Typist()
                typist.touches.thumbs = thumbs
                for letter in 0..<26 {
                    typist.touches.nextLetters = (0..<26).map { $0 == likely ? 1 : 0 }
                    typist.touches.nextSpace = 0
                    let key = Character(Letters.character(letter)), start = typist.middle(of: key)
                    typist.touches.began(1, at: start, time: 0)
                    #expect(typist.touches.look.pressed == [typist.touches.layout.index(of: .character(String(key)))!], "\(key), \(likely) likely")
                    typist.touches.cancelled(1)
                }
            }
        }
    }

    @Test func brokenNumbersAreNotTaken() {
        #expect(ThumbMiss([1, 2]) == nil && ThumbMiss(Array(repeating: .nan, count: 24)) == nil)
        #expect(ThumbMiss(Array(repeating: -1, count: 24)) == nil)
    }

    // MARK: Two thumbs

    /// Each thumb comes down before the other one lifts, and they lift in either order.
    @Test func overlappingThumbsLoseDoubleAndSwapNothing() {
        let sentence = "the quick brown fox jumps over the lazy dog and all the letters stay "
        for lifts in 0..<4 {
            let typist = Typist(), touches = typist.touches
            typist.desk.engine.rules = FieldRules(capitals: .none, corrects: false)
            var time = 0.0, held: (id: Int, at: CGPoint)?
            for (index, key) in sentence.enumerated() {
                let point = typist.middle(of: key)
                time += 0.03
                touches.began(index, at: point, time: time)
                let slid = CGPoint(x: point.x + (index % 2 == 0 ? 11 : -11), y: point.y + 7)
                touches.moved(index, to: slid, time: time + 0.01)
                time += 0.02
                if lifts == 3, index % 3 == 2 {
                    touches.ended(index, at: slid, time: time)
                    continue
                }
                if let held { touches.ended(held.id, at: held.at, time: time) }
                held = (index, slid)
                if lifts == 1, index % 4 == 0 { touches.ended(index, at: slid, time: time + 0.005); held = nil }
            }
            if let held { touches.ended(held.id, at: held.at, time: time + 0.1) }
            #expect(typist.text == sentence)
            #expect(touches.look == KeyLook())
        }
    }
}
