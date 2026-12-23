import CoreGraphics
import Testing
@testable import Onset

@MainActor
struct WaveformTests {
    /// Sound at one loudness, looked at 60 times a second.
    private func play(_ level: Float, seconds: Double, into track: WaveformTrack, from start: Double = 0) {
        for frame in 0...Int(seconds * 60) {
            let time = start + Double(frame) / 60
            track.advance(to: time, level: level, seconds: time)
        }
    }

    @Test func aBarStandsForFiftyMilliseconds() {
        let track = WaveformTrack()
        play(0.5, seconds: 1.04, into: track)
        #expect(track.levels.count == 20)
    }

    @Test func barsFillTheWidthFromTheStart() throws {
        let track = WaveformTrack()
        let silent = track.picture.bars(width: 243)
        #expect(silent.count == 41 && silent.allSatisfy { $0.level == 0 })

        play(0.5, seconds: 0.51, into: track)
        let early = track.picture.bars(width: 243)
        #expect(early.count == 41 && early.filter { $0.level > 0 }.count == 10)
        #expect(early.first?.level == 0 && early[39].level == 0.5)

        play(0.5, seconds: 5, into: track, from: 0.52)
        let late = track.picture.bars(width: 243)
        #expect(late.count == 41)
        let last = try #require(late.last)
        #expect(last.x + Tokens.Wave.waveformStrokeMac <= 243 && last.x > 230)
        // One comes while one goes, so the row is always equally long.
        #expect(abs(try #require(late.first).opacity + last.opacity - 1) < 0.001)
    }

    @Test func theNewestBarMovesSmoothlyFromFrameToFrame() {
        let track = WaveformTrack()
        play(0.5, seconds: 5, into: track)
        var second = track.picture.bars(width: 243)[1].x
        for frame in 1...12 {
            let time = 5 + Double(frame) / 120
            track.advance(to: time, level: 0.5, seconds: time)
            // The same bar, or the next one in its place.
            let moved = second - track.picture.bars(width: 243)[1].x
            #expect(moved > -6 && moved < 1.5)
            second = track.picture.bars(width: 243)[1].x
        }
    }

    @Test func aMicrophoneThatSaysNothingDrawsNoSound() {
        let track = WaveformTrack()
        play(0.8, seconds: 1, into: track)
        for frame in 1...60 { track.advance(to: 1 + Double(frame) / 60, level: 0.8, seconds: 1) }
        #expect(track.levels.last == 0)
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
