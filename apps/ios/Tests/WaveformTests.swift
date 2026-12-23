import CoreGraphics
import Testing
@testable import Onset

@MainActor
struct WaveformTests {
    private let width: CGFloat = 243

    private func levels(_ level: Float) -> [Float] { Array(repeating: level, count: DictationSession.levelCount) }

    /// Sound at one loudness, looked at 60 times a second.
    private func play(_ level: Float, seconds: Double, into sound: WaveSound, from start: Double = 0) {
        for frame in 0...Int(seconds * 60) {
            let time = start + Double(frame) / 60
            sound.advance(to: time, newest: levels(level), seconds: time)
        }
    }

    private func heights(_ sound: WaveSound) -> [CGFloat] { sound.picture.bars(width: width).map(\.level) }

    @Test func theBarsStandStillAndFillTheWidth() {
        let sound = WaveSound()
        let before = sound.picture.bars(width: width)
        #expect(before.count == 41 && before.allSatisfy { $0.level == 0 })
        #expect(before.first?.x == 0 && before.last.map { $0.x + Tokens.Wave.waveformStrokeMac } == width)
        play(1, seconds: 1, into: sound)
        #expect(sound.picture.bars(width: width).map(\.x) == before.map(\.x))
        #expect(sound.picture.bars(width: 1).isEmpty)
    }

    @Test func aLouderVoiceIsHigherAndWider() throws {
        let shapes = [Float(0.15), 0.5, 1].map { level in
            let sound = WaveSound()
            play(level, seconds: 1, into: sound)
            return heights(sound)
        }
        let spread = shapes.map { $0.filter { $0 > 0.02 }.count }
        let top = try shapes.map { try #require($0.max()) }
        #expect(spread[0] < spread[1] && spread[1] < spread[2] && spread[2] == 41)
        #expect(top[0] < 0.2 && top[1] < 0.55 && top[2] > 0.85)
    }

    @Test func theVoiceStartsInTheMiddle() {
        let sound = WaveSound()
        play(0, seconds: 0.5, into: sound)
        play(1, seconds: 0.1, into: sound, from: 0.52)
        let early = heights(sound)
        #expect(early[20] > 0.3 && early[4] == 0 && early[36] == 0)
        play(1, seconds: 0.4, into: sound, from: 0.64)
        #expect(heights(sound)[4] > 0.1 && heights(sound)[36] > 0.1)
    }

    @Test func aWordIsSeenWithinATenthOfASecondAndGoneSoonAfter() {
        let sound = WaveSound()
        play(0, seconds: 1, into: sound)
        play(1, seconds: 0.1, into: sound, from: 1.01)
        #expect(heights(sound)[17...23].contains { $0 > 0.5 })
        play(0, seconds: 0.5, into: sound, from: 1.12)
        #expect(heights(sound).allSatisfy { $0 < 0.05 })
    }

    @Test func nothingJumpsFromFrameToFrame() {
        let sound = WaveSound()
        var before = heights(sound)
        for frame in 0..<240 {
            let time = Double(frame) / 60
            // Words with gaps between them.
            sound.advance(to: time, newest: levels(frame / 15 % 2 == 0 ? 1 : 0), seconds: time)
            let now = heights(sound)
            #expect(zip(before, now).allSatisfy { abs($0 - $1) <= 0.5 })
            before = now
        }
    }

    @Test func soundThatComesInLumpsLosesNoWord() {
        let sound = WaveSound()
        play(0, seconds: 0.5, into: sound)
        // The view was busy for half a second, and the word was at its start.
        sound.advance(to: 1, newest: levels(0).dropLast(9) + [0.9] + Array(repeating: 0, count: 8), seconds: 1)
        play(0, seconds: 0.05, into: sound, from: 1.01)
        #expect(sound.trail.contains { $0 > 0.3 })
    }

    @Test func aMicrophoneThatSaysNothingDrawsNoSound() {
        let sound = WaveSound()
        play(0.8, seconds: 1, into: sound)
        for frame in 1...60 { sound.advance(to: 1 + Double(frame) / 60, newest: levels(0.8), seconds: 1) }
        #expect(heights(sound).allSatisfy { $0 < 0.05 })
    }

    @Test func liveWordsKeepTheEndAndCutAtAWord() {
        let words = (1...200).map { "word\($0)" }.joined(separator: " ")
        let end = LiveWords.end(of: words)
        #expect(words.hasSuffix(end) && end.hasPrefix("word") && end.count < 420 && end.count > 180)
        #expect(LiveWords.end(of: "short") == "short")
        // The cut stays where it is while the next words arrive.
        #expect(LiveWords.end(of: words + " and").hasPrefix(end))
    }
}
