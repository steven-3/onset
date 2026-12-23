import Foundation

/// One place on the path of a swipe, in keys (see `KeyGrid`), with the time the finger was there.
nonisolated struct SwipePoint: Equatable, Sendable {
    var x: CGFloat
    var y: CGFloat
    var time: TimeInterval
}

/// Turns a swipe into the words it most likely spells.
nonisolated final class SwipeDecoder {
    struct Guess: Equatable {
        var text: String
        /// The word in the list, nil for one of the user’s own.
        var word: Int?
        var score: Float
    }

    // How the shape, the language and the whole line weigh against each other. Set on swipes of
    // people who are in no test.
    static let languageWeight: Float = 0.7
    /// For each letter the finger touches: chances that multiply up frown on long words.
    static let letterWorth: Float = 1.5
    /// For each key’s width between the swipe and the straight line through the word’s letters.
    static let distanceWeight: Float = 2

    private let words: WordList
    private let model: () -> SwipeModel?
    private let beam: WordBeam
    private var frames = SwipeFrames()

    /// `model` is asked for at each swipe, and held no longer.
    init(words: WordList, model: @autoclosure @escaping () -> SwipeModel?) {
        self.words = words
        self.model = model
        beam = WordBeam(words: words)
    }

    func guesses(for path: [SwipePoint], after previous: WordList.Previous, own: OwnWords, limit: Int) -> [Guess] {
        guard path.count > 1, let model = model() else { return [] }
        frames.fill(from: path)
        model.read(frames.frames)
        let count = frames.frames.count
        let line = SwipeLine(path)
        var found: [Guess] = []

        for beginning in beam.run(model.chances, frames: count) {
            let shape = log(beginning.total) + beam.scale
            var node: Int? = Int(beginning.node), fit: Float?
            while let here = node {
                for word in words.words(at: here) where !words.isHidden(word) {
                    // All words of one beginning are the same line.
                    fit = fit ?? shape + Self.fit(of: Letters.merged(Letters.of(words.text(of: word)) ?? []), to: line)
                    let score = fit! + Self.languageWeight * words.logLikelihood(of: word, after: previous)
                    found.append(Guess(text: "", word: word, score: score))
                }
                // "to" and "too" are one swipe.
                node = words.child(of: here, letter: words.letter(here))
            }
        }
        for own in own.all {
            guard let shape = Self.shape(of: own.merged, in: model.chances, frames: count) else { continue }
            found.append(Guess(text: own.text, word: nil, score: shape + Self.fit(of: own.merged, to: line) + Self.languageWeight * own.logShare))
        }

        var best: [Guess] = []
        while best.count < limit, let index = found.indices.max(by: { found[$0].score < found[$1].score }) {
            var guess = found.remove(at: index)
            if let word = guess.word { guess.text = words.text(of: word) }
            if !best.contains(where: { $0.text == guess.text }) { best.append(guess) }
        }
        return best
    }

    /// What the word’s letters say apart from the model.
    private static func fit(of letters: [Int], to line: SwipeLine) -> Float {
        letterWorth * Float(letters.count) - distanceWeight * line.distance(to: letters)
    }

    /// Logarithm of how well `letters` fit the frames, for words that are not in the list.
    private static func shape(of letters: [Int], in chances: [Float], frames: Int) -> Float? {
        guard frames >= letters.count, let first = letters.first, let last = letters.last else { return nil }
        // A quick look at both ends: an address book has thousands of names.
        let near = min(8, frames)
        guard (0..<near).contains(where: { chances[$0 * SwipeModel.outputs + first] > 0.01 }),
              (frames - near..<frames).contains(where: { chances[$0 * SwipeModel.outputs + last] > 0.01 }) else { return nil }
        var held = [Float](repeating: 0, count: letters.count)
        var passed = [Float](repeating: 0, count: letters.count + 1)
        passed[0] = 1
        var scale: Float = 0
        for frame in 0..<frames {
            let row = frame * SwipeModel.outputs
            let between = chances[row + SwipeModel.between]
            var top: Float = 0
            for index in stride(from: letters.count - 1, through: 0, by: -1) {
                let reached = passed[index] + (index > 0 ? held[index - 1] : 0)
                passed[index + 1] = (passed[index + 1] + held[index]) * between
                held[index] = (held[index] + reached) * chances[row + letters[index]]
                top = max(top, held[index], passed[index + 1])
            }
            passed[0] *= between
            top = max(top, passed[0])
            guard top > 0 else { return nil }
            for index in letters.indices {
                held[index] /= top
                passed[index + 1] /= top
            }
            passed[0] /= top
            scale += log(top)
        }
        let end = held[letters.count - 1] + passed[letters.count]
        return end > 1e-20 ? log(end) + scale : nil
    }
}
