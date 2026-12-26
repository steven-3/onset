import Foundation
import Testing
@testable import Onset

@Suite struct SwipeDecoderTests {
    private struct Check: Decodable {
        var path: [[Double]]
        var frames: [[Float]]
        var chances: [[Float]]
    }

    /// The phone computes what the training computed. Without this a changed constant on one side
    /// would only show as swipes getting a little worse.
    @Test func theModelReadsAPathLikeItsTraining() throws {
        let file = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "swipe-model-check.json")
        let check = try JSONDecoder().decode(Check.self, from: Data(contentsOf: file))
        var frames = SwipeFrames()
        frames.fill(from: check.path.map { SwipePoint(x: $0[0], y: $0[1], time: $0[2]) })
        try #require(frames.frames.count == check.frames.count)
        for (mine, theirs) in zip(frames.frames, check.frames) {
            #expect(abs(mine.x - theirs[0]) < 0.002 && abs(mine.y - theirs[1]) < 0.002 && abs(mine.movement - theirs[2]) < 0.01)
        }
        let model = try #require(Desk.data.swipes)
        model.read(frames.frames)
        for (row, theirs) in check.chances.enumerated() {
            for (column, chance) in theirs.enumerated() {
                #expect(abs(model.chances[row * SwipeModel.outputs + column] - chance) < 0.02)
            }
        }
    }

    private func guesses(_ path: [SwipePoint], after word: String? = nil, own: OwnWords = OwnWords()) -> [String] {
        let words = Desk.data.words
        return SwipeDecoder(words: words, model: Desk.data.swipes)
            .guesses(for: path, after: word.flatMap { words.word($0) }.map { .word($0) } ?? .unknown, own: own, limit: 3).map(\.text)
    }

    @Test func cleanSwipesGiveTheirWord() {
        for word in ["hello", "keyboard", "because", "little", "tomorrow", "question", "banana", "good", "people", "it’s"] {
            #expect(guesses(Desk.path(word)).first == word)
        }
    }

    @Test func theWordBeforeSettlesWhatTheShapeCannot() {
        // One line across the keys: "to" and "too".
        #expect(guesses(Desk.path("to"), after: "want").first == "to")
        #expect(guesses(Desk.path("too"), after: "me").first == "too")
    }

    @Test func theWholeLineIsLaidBesideTheWord() throws {
        func distance(_ swiped: String, _ word: String) -> Float {
            SwipeLine(Desk.path(swiped)).distance(to: Letters.merged(Letters.of(word)!))
        }
        for word in ["hello", "keyboard", "to", "question", "a", "banana"] { #expect(distance(word, word) < 0.05) }
        // Down to b and back is no part of "the".
        #expect(distance("table", "tale") > 0.7)
        #expect(distance("a", "at") > 3)
        #expect(SwipeLine([]).distance(to: []) == 0)
        #expect(SwipeLine([SwipePoint(x: 4, y: 1, time: 0)]).distance(to: [5]) < 0.6)
    }

    @Test func swipedSlursAreNotGuessed() {
        let words = Desk.data.words
        for word in (0..<words.wordCount).filter(words.isHidden).enumerated().filter({ $0.offset % 9 == 0 }).map(\.element) {
            let text = words.text(of: word)
            #expect(!guesses(Desk.path(text)).contains { $0.lowercased() == text.lowercased() })
        }
    }

    @Test func aTouchThatHardlyMovesOrIsEmptyDoesNoHarm() {
        #expect(guesses([]).isEmpty)
        #expect(guesses([SwipePoint(x: 1, y: 1, time: 0)]).isEmpty)
        let still = (0..<200).map { SwipePoint(x: 4, y: 1, time: Double($0) * 0.016) }
        #expect(guesses(still).count <= 3)
        // Off the keys, over the bar and back, with a clock that jumps.
        let wild = (0..<3000).map { SwipePoint(x: CGFloat($0 % 17) - 4, y: CGFloat($0 % 5) - 2, time: Double($0 % 7)) }
        #expect(guesses(wild).count <= 3)
    }

    @Test func everyHalfNumberKeepsItsValue() {
        // Those with the highest exponent are infinite or no number at all. A model has none.
        let halves = (0...UInt16.max).filter { $0 >> 10 & 31 != 31 }
        let floats = WeightFile.floats(halves.withUnsafeBytes { Data($0) }, count: halves.count)
        for (half, float) in zip(halves, floats) {
            let exponent = Int(half >> 10 & 31), fraction = Float(half & 1023) / 1024
            let size = exponent == 0 ? fraction * exp2(-14) : (1 + fraction) * exp2(Float(exponent - 15))
            #expect(float.bitPattern == (half & 0x8000 == 0 ? size : -size).bitPattern)
        }
    }

    @Test func aFileThatIsSomethingElseIsRefused() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "onset-\(UUID().uuidString).bin")
        defer { try? FileManager.default.removeItem(at: file) }
        try Data("ONWD".utf8 + [UInt8](repeating: 0xFF, count: 400)).write(to: file)
        #expect(throws: (any Error).self) { try WordList(contentsOf: file) }
        #expect(throws: (any Error).self) { try SwipeModel(contentsOf: file) }
    }

    /// The whole of it fits in what a keyboard may use many times over.
    @Test func theFilesStaySmall() throws {
        let folder = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../../Keyboard/Keys").standardized
        let sizes = try ["words.bin", "swipes.bin"].map {
            try #require(FileManager.default.attributesOfItem(atPath: folder.appending(path: $0).path())[.size] as? Int)
        }
        #expect(sizes.reduce(0, +) < 10_000_000)
        #expect(Desk.data.words.wordCount > 60_000)
    }
}
