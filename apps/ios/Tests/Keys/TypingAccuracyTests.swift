import Foundation
import Testing
@testable import Onset

/// How often swiping and tapping give the word that was meant. The numbers are printed, so a
/// change to the model, the word list or the weights shows what it did; the limits only catch a
/// real step back.
///
/// None of these swipes or sentences were used to train or tune anything.
@Suite(.serialized) struct TypingAccuracyTests {
    /// 600 swipes by hundreds of people on their own phones, from the test part of
    /// swipe.futo.org (MIT, see THIRD_PARTY.md). Sentences from Wikipedia, so harder than chat.
    @Test func swipesByPeople() throws {
        let result = score(try HumanSwipe.all("human-swipes.bin").map { ($0.word, $0.before, $0.path) })
        print("swipes by people: \(result)")
        #expect(result.first > 0.86 && result.three > 0.91)
    }

    /// Ten swipes each by 60 more people, from the everyday sentences of the same site.
    @Test func everydaySwipesByPeople() throws {
        let result = score(try HumanSwipe.all("everyday-swipes.bin").map { ($0.word, $0.before, $0.path) })
        print("everyday swipes by people: \(result)")
        #expect(result.first > 0.925 && result.three > 0.98)
    }

    /// Paths made up to be bad: they cut corners, shake, overshoot and miss the first and last key.
    @Test(arguments: [(0.6, 0.90, 0.97), (1.0, 0.84, 0.94), (1.5, 0.65, 0.80)])
    func sloppySwipes(_ sloppiness: Double, first: Double, three: Double) {
        var finger = SloppyFinger(seed: 11, sloppiness: sloppiness)
        let result = score(Self.everydayWords(400).map { ($0, nil, finger.swipe($0)) })
        print("sloppy swipes at \(sloppiness), no word before: \(result)")
        #expect(result.first > first && result.three > three)
    }

    /// Whole sentences tapped by fingers that scatter around each key. At 0.25 of a key one word
    /// in five has a wrong letter, at 0.32 nearly every second one.
    @Test(arguments: [(0.0, 0.004), (0.25, 0.035), (0.32, 0.07)])
    func scatteredTaps(_ scatter: Double, mostWrong: Double) {
        var finger = SloppyFinger(seed: 5, sloppiness: 0)
        var words = 0, slips = 0, wrong = 0
        for sentence in Self.sentences {
            let desk = Desk("", rules: FieldRules(capitals: .none))
            for word in sentence.split(separator: " ").map(String.init) {
                let start = desk.before, meant = Letters.of(word)!
                var typed: [Int] = []
                for letter in meant {
                    let touch = LetterTouch(at: finger.tap(letter, scatter: scatter), odds: desk.engine.nextLetters)
                    typed.append(touch.letter)
                    desk.send(.character(Letters.character(touch.letter), candidates: touch.candidates))
                }
                desk.send(.space)
                words += 1
                if typed != meant { slips += 1 }
                if Letters.of(desk.before.dropFirst(start.count).dropLast()) != meant { wrong += 1 }
                desk.before = start + word + " "
                desk.engine.contextChanged(before: desk.before, after: "")
            }
        }
        print("taps scattered by \(scatter): \(slips) of \(words) words typed wrong, \(wrong) still wrong after correction")
        #expect(Double(wrong) / Double(words) <= mostWrong)
    }

    private struct Score: CustomStringConvertible {
        var first = 0.0, three = 0.0, middle = 0.0, slowest = 0.0
        var description: String {
            String(format: "first %.1f%%, in the three %.1f%%, %.1f ms in the middle, %.1f ms at most",
                   first * 100, three * 100, middle, slowest)
        }
    }

    private func score(_ swipes: [(word: String, before: String?, path: [SwipePoint])]) -> Score {
        let words = Desk.data.words
        let decoder = SwipeDecoder(words: words, model: Desk.data.swipes)
        var score = Score(), times: [Double] = []
        for (word, before, path) in swipes {
            let previous: WordList.Previous = switch before {
            case nil: .unknown
            case ""?: .sentenceStart
            case let text?: words.word(text).map { .word($0) } ?? .unknown
            }
            var guesses: [String] = []
            times.append(ContinuousClock().measure {
                guesses = decoder.guesses(for: path, after: previous, own: OwnWords(), limit: 3).map(\.text)
            } / .milliseconds(1))
            let letters = guesses.map { Letters.of($0) }
            if letters.first == Letters.of(word) { score.first += 1 }
            if letters.contains(Letters.of(word)) { score.three += 1 }
        }
        times.sort()
        score.first /= Double(swipes.count)
        score.three /= Double(swipes.count)
        score.middle = times[times.count / 2]
        score.slowest = times.last ?? 0
        return score
    }

    /// Words of three letters and more from the common half of the list, the same on every run.
    private static func everydayWords(_ count: Int) -> [String] {
        let words = Desk.data.words
        var dice = Dice(seed: 99), chosen: [String] = []
        while chosen.count < count {
            let word = Int.random(in: 0..<words.wordCount, using: &dice)
            let text = words.text(of: word)
            guard text.count > 2, text.allSatisfy(\.isLowercase), !words.isHidden(word), words.logShare(word) > -13.8 else { continue }
            chosen.append(text)
        }
        return chosen
    }

    /// Written for this test, the way people write to each other.
    private static let sentences = """
        are you still coming to dinner on friday
        i think we should leave a bit earlier than last time
        can you pick up some milk and bread on the way home
        the train was late again so i missed the first meeting
        sorry i did not see your message until now
        what time does the film start tonight
        my sister is moving to a bigger flat next month
        let me know when you get there safely
        we could try that new place near the station
        he said the results will be ready by thursday
        please send me the photos from the weekend
        i left my keys on the kitchen table this morning
        do you want to share a taxi to the airport
        the weather looks awful so bring a coat
        thanks for helping with the garden yesterday
        nobody told me that the office was closed today
        that sounds great see you around eight
        have you finished the report for your manager
        it was lovely to meet your parents at the party
        i would rather walk because the bus takes forever
        could you ask the doctor about my prescription
        we need three more chairs and another bottle of wine
        the children fell asleep before the end of the story
        maybe she forgot to charge her phone
        this recipe needs twice as much garlic
        remember to water the plants while we are away
        they painted the whole house bright yellow
        my laptop keeps freezing whenever i open a video
        is there anything you would like for your birthday
        the match was cancelled because of heavy rain
        """.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }
}
