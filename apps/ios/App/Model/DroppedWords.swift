import Foundation

/// The words of a sentence, and whether a mode leaves them out.
struct SaidWord: Equatable {
    let text: String
    let isDropped: Bool

    /// Compares what was said with what the mode writes. A word that was swapped for another
    /// (“two” for “2”) is not dropped, it is written differently.
    static func compare(said: String, written: String) -> [SaidWord] {
        let words = said.split(separator: " ").map(String.init)
        let (from, to) = (words.map(plain), written.split(separator: " ").map { plain(String($0)) })

        // Longest common run of words, by the usual table.
        var length = Array(repeating: Array(repeating: 0, count: to.count + 1), count: from.count + 1)
        for i in from.indices.reversed() {
            for j in to.indices.reversed() {
                length[i][j] = from[i] == to[j]
                    ? length[i + 1][j + 1] + 1 : max(length[i + 1][j], length[i][j + 1])
            }
        }

        var dropped = Set<Int>()
        var (i, j) = (0, 0)
        while i < from.count {
            var missing: [Int] = []
            var added = 0
            while i < from.count || j < to.count {
                if i < from.count, j < to.count, from[i] == to[j] { break }
                if j == to.count || (i < from.count && length[i + 1][j] >= length[i][j + 1]) {
                    missing.append(i)
                    i += 1
                } else {
                    added += 1
                    j += 1
                }
            }
            // The last missing words are the ones the added words replaced.
            dropped.formUnion(missing.dropLast(added))
            i += 1
            j += 1
        }
        return words.enumerated().map { SaidWord(text: $1, isDropped: dropped.contains($0)) }
    }

    private static func plain(_ word: String) -> String {
        word.lowercased().trimmingCharacters(in: .punctuationCharacters)
    }
}
