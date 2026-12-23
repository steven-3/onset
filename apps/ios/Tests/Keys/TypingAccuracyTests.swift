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

    /// Whole sentences by thumbs that scatter around each key and the space bar, in parts of a key,
    /// and that sit so many points beside and below it. They go through the keys as real ones do, so
    /// a thumb can also hit space, delete, shift or return by mistake. Apple’s keyboard got sentences
    /// like these wrong by 0.6 of 100 words at 0.25, 1.7 at 0.32 and 4.3 at 0.4 (iOS 27.2). Ours loses
    /// every tap that lands below its view, which Apple’s does not: one space in fourteen at 0.32.
    @Test(arguments: [(0.0, 0.0, 0.0, 0.0), (0.25, 0, 0, 0.015), (0.32, 0, 0, 0.035), (0.4, 0, 0, 0.115), (0.32, 3, 4, 0.035), (0.25, 0, 13, 0.05)])
    func scatteredTaps(_ scatter: Double, across: Double, down: Double, mostWrong: Double) {
        var finger = SloppyFinger(seed: 5, sloppiness: 0)
        let typist = Typist()
        var words = 0, wrong: [String] = []
        for _ in 0..<2 {
            for sentence in Self.sentences {
                typist.clear()
                for key in sentence + " " {
                    typist.tap(key, missing: finger.miss(scatter: scatter, across: across, down: down))
                }
                let meant = sentence.split(separator: " ").map(String.init)
                words += meant.count
                wrong += Self.missing(meant, in: typist.text)
            }
        }
        print("thumbs at \(scatter), \(across) beside and \(down) below: \(wrong.count) of \(words) words wrong: \(wrong.prefix(20))")
        #expect(Double(wrong.count) / Double(words) <= mostWrong)
    }

    /// Words of the vocabulary, names and rare words, typed with care. Apple’s keyboard changed 10 of
    /// 100 names and foreign words.
    @Test func wordsTypedOnPurposeStay() {
        let list = Desk.data.words
        var dice = Dice(seed: 41), finger = SloppyFinger(seed: 6, sloppiness: 0), rare: [String] = []
        while rare.count < 300 {
            let word = Int.random(in: 0..<list.wordCount, using: &dice), text = list.text(of: word)
            guard text.count > 2, text.allSatisfy(\.isLowercase), text.allSatisfy(\.isASCII), !list.isHidden(word), list.logShare(word) < -11.5
            else { continue }
            rare.append(text)
        }
        let taught = ["zorvex", "quellnor", "mirelda", "tavrik"]
        for (name, words, most) in [("rare", rare, 0.03), ("taught", taught, 0)] {
            let typist = Typist(vocabulary: taught)
            var changed: [String] = []
            for word in words {
                typist.clear()
                for key in "the " + word + " " { typist.tap(key, missing: finger.miss(scatter: 0.12, across: 0, down: 0)) }
                if typist.text.lowercased() != "the " + word + " " { changed.append(word + ">" + typist.text.dropFirst(4)) }
            }
            print("\(name) words changed: \(changed.count) of \(words.count): \(changed)")
            #expect(Double(changed.count) <= most * Double(words.count))
        }
    }

    /// The words that did not arrive, by the longest row of words that did.
    private static func missing(_ meant: [String], in text: String) -> [String] {
        let got = text.lowercased().replacing("’", with: "").split(separator: " ").map { $0.filter(\.isLetter) }
        var best = Array(repeating: Array(repeating: 0, count: got.count + 1), count: meant.count + 1)
        for i in meant.indices.reversed() {
            for j in got.indices.reversed() {
                best[i][j] = meant[i] == got[j] ? best[i + 1][j + 1] + 1 : max(best[i + 1][j], best[i][j + 1])
            }
        }
        var i = 0, j = 0, lost: [String] = []
        while i < meant.count {
            if j < got.count, meant[i] == got[j] { (i, j) = (i + 1, j + 1) } else if j < got.count, best[i][j + 1] >= best[i + 1][j] { j += 1 } else {
                lost.append(meant[i])
                i += 1
            }
        }
        return lost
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

    /// Written for this test, the way people write to each other. Not for tuning.
    private static let sentences = """
        i am running ten minutes behind but save me a seat
        did you hear back from the landlord about the heating
        we ended up staying at the lake until dark
        grab some onions and a lemon if you pass the market
        the new teacher seems friendly and very patient
        my cousin is getting married in october
        there was a long queue at the bank today
        could you water my tomatoes while i am gone
        the movie was too long but the music was beautiful
        i put your charger in the top drawer
        let me check with my wife and get back to you
        the cat knocked over a glass of juice
        he promised to paint the fence before winter
        are we meeting at your place or mine
        that cake looked amazing who made it
        i will call the dentist first thing tomorrow
        the wifi stopped working right after the storm
        we need to leave by seven to catch the ferry
        she sent a picture of the baby sleeping
        do not worry about the money pay me later
        my knee is feeling much better this week
        the bakery on the corner has fresh bagels
        what was the name of that song again
        i am so proud of you for finishing the race
        they moved the concert inside because of the wind
        can you remind me to buy stamps
        our flight lands just before midnight
        the soup needs more salt and a little pepper
        i lost track of time and burned the rice
        grandma wants everyone to visit for the holidays
        the kitchen light keeps flickering for some reason
        have a safe trip and text me from the hotel
        i found an old photo of us at the zoo
        he is allergic to nuts so skip the brownies
        the printer is out of paper again
        you were right about the shortcut through the park
        we could split the bill three ways
        my boss approved the days off in august
        the puppy chewed through another pair of shoes
        it is getting late so i am going to bed
        """.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }
}
