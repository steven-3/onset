import Foundation

/// How much a row of letters looks like an English word. It tells a name from a word that was hit
/// badly: "marlow" could be one, "thwb" could not.
///
/// 27 letters after 27 after 27, where 0 stands for the edge of the word: how unlikely each is, in
/// steps of a sixteenth. `scripts/ios-words/letters.py` writes it from the word list.
nonisolated struct LetterModel: Sendable {
    private let steps: [UInt8]

    init(contentsOf url: URL) throws {
        steps = [UInt8](try Data(contentsOf: url))
        guard steps.count == 27 * 27 * 27 else { throw WordList.Problem.notAWordFile }
    }

    /// Natural logarithm of how likely the letters are, 0 for a.
    func log(of letters: [Int]) -> Float {
        var row = 0, sum = 0
        for letter in letters + [-1] {
            sum += Int(steps[row * 27 + letter + 1])
            row = (row * 27 + letter + 1) % 729
        }
        return -Float(sum) / 16
    }
}
