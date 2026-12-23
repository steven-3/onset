import Foundation
import Testing
@testable import Onset

@MainActor
struct StartNoteTests {
    @Test func keepsTheLastTwentyNewestFirst() throws {
        let folder = LinkFolder(url: FileManager.default.temporaryDirectory.appending(path: "starts-\(UUID().uuidString)"))
        defer { try? FileManager.default.removeItem(at: folder.url) }
        let notes = StartNotes(folder: folder)
        #expect(notes.all.isEmpty)
        for number in 1...23 { notes.add(StartNote(total: Double(number))) }
        #expect(notes.all.map(\.total) == (4...23).reversed().map(Double.init))
    }

    @Test func aSlowStartExplainsItself() {
        let slow = StartNote(
            at: Date(timeIntervalSince1970: 0), total: 1.84, waited: 0, page: .missing, pageReady: 1.21, recognizer: 0.02,
            microphone: 1.62, outlet: 1.3, isOwnMicrophone: false, warnings: 1, endings: 2,
            gaveBack: 0.21)
        #expect(slow.time == "1.8 s")
        #expect(slow.steps == "page loaded anew 1.2, recognizer 0.02, microphone 1.6, sound path 1.3, "
            + "headset microphone, low memory 1×, iOS ended the page 2×, the one before gave the sound back in 0.2")
        #expect(StartNotes.text([slow], build: "0.1.0 (7)").hasSuffix(": 1.8 s, \(slow.steps)"))
        #expect(StartNote(way: .app, end: .failed, total: 1, waited: 0.4).steps == "failed, the Onset app listened, waited 0.4")
    }

    // MARK: What the bar tells

    @Test func aStartIsToldOnceWithTheTimeFromTheTap() {
        let bench = BarBench()
        bench.tapDictate()
        bench.clock.pass(0.25)
        bench.say("see")
        bench.say("see you")
        #expect(bench.starts.map(\.end) == [.listening])
        #expect(abs(bench.starts[0].total - 0.3) < 0.001 && bench.starts[0].waited == 0 && !bench.starts[0].isApp)
    }

    @Test func whoeverGivesUpIsCountedToo() {
        let bench = BarBench()
        bench.tapDictate()
        bench.clock.pass(1.95)
        bench.bar.handle(.cancelTapped)
        #expect(bench.starts.map(\.end) == [.stopped])
        #expect(abs(bench.starts[0].total - 2) < 0.001)
    }

    @Test func aMicrophoneThatNeverOpensHasFailed() {
        let bench = BarBench()
        bench.tapDictate()
        bench.voice.finish("", problem: .needsApp)
        #expect(bench.starts.map(\.end) == [.failed])
        bench.tapDictate()
        bench.clock.pass(6)
        #expect(bench.starts.map(\.end) == [.failed, .failed])
    }

    @Test func anAppThatDoesNotAnswerCountsAsWaiting() {
        let bench = BarBench()
        bench.isAppReady = true
        bench.tapDictate()
        bench.clock.pass(0.95)
        bench.app.finish("", problem: .needsApp)
        bench.clock.pass(0.2)
        bench.say("hello")
        #expect(bench.starts.count == 1)
        #expect(abs(bench.starts[0].waited - 1) < 0.001 && abs(bench.starts[0].total - 1.2) < 0.001 && !bench.starts[0].isApp)
    }
}
