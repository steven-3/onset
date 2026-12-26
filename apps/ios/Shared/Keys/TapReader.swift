import Foundation

/// Finds the words a row of taps may have meant: the wrong key hit, a letter missed, doubled or
/// swapped with the next, weighed against how common the word is after the one before it.
nonisolated final class TapReader {
    struct Reading: Equatable {
        var text: String
        var word: Int?
        /// How far the taps are from this word. 0 when it was typed exactly.
        var cost: Float
        /// Shape and language together; higher is better.
        var score: Float
        /// The word goes on after the last tap.
        var isLonger = false
    }

    // Set on simulated typing over words that are in no test.
    static let languageWeight: Float = 0.66
    private static let extraTap: Float = 8
    private static let missedLetter: Float = 5.5
    /// One l where two belong, or two where one does.
    private static let doubled: Float = 3.5
    private static let swapped: Float = 4.2
    private static let costLimit: Float = 18
    private static let perLetterToCome: Float = 0.35

    private static let far: Float = 6
    private static let near: Float = 2

    private struct State { var node: Int32, cost: Float }

    private let words: WordList
    private var lists: [[State]] = []
    /// The taps `lists` was filled for.
    private var walked: [Tap] = []
    private var table = NodeTable()

    /// How many beginnings of words it keeps in mind after each tap.
    private let width: Int

    init(words: WordList, width: Int = 220) { (self.words, self.width) = (words, width) }

    /// The words that fit, best first. With `goingOn`, also words that only begin like the taps.
    func readings(of taps: [Tap], after previous: WordList.Previous, own: OwnWords,
                  goingOn: Bool, limit: Int) -> [Reading] {
        guard !taps.isEmpty, taps.count <= 24 else { return [] }
        let ends = walk(taps)
        var found: [Reading] = []
        for state in ends {
            let node = Int(state.node)
            for word in words.words(at: node) where !words.isHidden(word) {
                found.append(reading(word, cost: state.cost, previous: previous))
            }
        }
        if goingOn {
            for state in ends.sorted(by: { value($0) > value($1) }).prefix(12) {
                addLonger(than: state, previous: previous, to: &found)
            }
        }
        for word in own.all {
            guard Self.couldBegin(word.letters, taps), let cost = Self.cost(of: word.letters, taps: taps, goingOn: goingOn) else { continue }
            let toCome = Float(max(0, word.letters.count - taps.count))
            let isLonger = goingOn && word.letters.count > taps.count + 1
            found.append(Reading(
                text: word.text, word: nil, cost: cost,
                score: -cost + Self.languageWeight * word.logShare - (isLonger ? toCome * Self.perLetterToCome : 0),
                isLonger: isLonger))
        }

        found.sort { $0.score > $1.score }
        var best: [Reading] = []
        for var reading in found where best.count < limit {
            if let word = reading.word { reading.text = words.text(of: word) }
            if !best.contains(where: { $0.text == reading.text }) { best.append(reading) }
        }
        return best
    }

    /// What comes after the word so far: how likely each letter is, and that the word is over.
    struct Next: Equatable {
        var letters: [Float] = []
        var space: Float = unknownEnd
        /// For words nobody knows.
        static let unknownEnd: Float = 0.2
    }

    func next(after taps: [Tap], previous: WordList.Previous) -> Next {
        var chances = [Float](repeating: 0, count: 26), end: Float = 0
        if taps.isEmpty {
            for word in words.followers(of: previous, limit: 400) {
                guard let first = words.text(of: word).first, let letter = Letters.of(String(first))?.first else { continue }
                chances[letter] += exp(words.logLikelihood(of: word, after: previous))
            }
            for child in words.children(WordList.root) { chances[words.letter(child)] += exp(words.logBestShare(child)) * 0.5 }
        } else {
            // Over all words the taps could be the beginning of, not only over what was typed.
            let ends = walk(taps)
            let nearest = ends.lazy.map(\.cost).min() ?? 0
            for state in ends where state.cost < nearest + Self.far {
                let node = Int(state.node), chance = exp(nearest - state.cost)
                for child in words.children(node) { chances[words.letter(child)] += chance * exp(words.logBestShare(child)) }
                end += chance * (words.words(at: node).lazy.map { exp(self.words.logShare($0)) }.max() ?? 0)
            }
        }
        let sum = chances.reduce(0, +)
        guard sum + end > 0 else { return Next() }
        return Next(letters: sum > 0 ? chances.map { $0 / sum } : [], space: end / (sum + end))
    }

    private func reading(_ word: Int, cost: Float, previous: WordList.Previous) -> Reading {
        Reading(text: "", word: word, cost: cost,
                score: -cost + Self.languageWeight * words.logLikelihood(of: word, after: previous))
    }

    // MARK: Over the word tree

    private func value(_ state: State) -> Float {
        -state.cost + Self.languageWeight * words.logBestShare(Int(state.node))
    }

    /// Every node all taps can lead to. `lists[i]` holds what the first i taps lead to, and stays
    /// for the next letter, which then costs one step instead of the whole word.
    private func walk(_ taps: [Tap]) -> [State] {
        let kept = zip(taps, walked).prefix { $0 == $1 }.count
        walked = taps
        while lists.count < taps.count + 1 { lists.append([]) }
        if lists[0].isEmpty { lists[0].append(State(node: Int32(WordList.root), cost: 0)) }
        for index in kept..<taps.count {
            lists[index + 1].removeAll(keepingCapacity: true)
            table.clear()
            follow(taps[index], from: lists[index], to: index + 1)
            if index > 0 { followSwapped(taps[index - 1], taps[index], from: lists[index - 1], to: index + 1) }
            keepBest(in: index + 1)
        }
        return lists[taps.count]
    }

    private func follow(_ tap: Tap, from states: [State], to index: Int) {
        for state in states {
            let node = Int(state.node), letter = words.letter(node)
            // The tap was one too many. Cheap when it repeats the letter before.
            add(node, state.cost + (tap.letter == letter ? Self.doubled : Self.extraTap), at: index)
            for child in words.children(node) {
                let next = words.letter(child)
                add(child, state.cost + tap.cost[next], at: index)
                // `next` was missed and this tap is the letter behind it.
                let missed = state.cost + (next == letter ? Self.doubled : Self.missedLetter)
                guard missed < Self.costLimit else { continue }
                for grandchild in words.children(child) {
                    add(grandchild, missed + tap.cost[words.letter(grandchild)], at: index)
                }
            }
        }
    }

    /// Two taps in the wrong order.
    private func followSwapped(_ first: Tap, _ second: Tap, from states: [State], to index: Int) {
        guard first.letter != second.letter else { return }
        for state in states {
            for child in words.children(Int(state.node)) {
                let cost = state.cost + Self.swapped + second.cost[words.letter(child)]
                guard cost < Self.costLimit else { continue }
                for grandchild in words.children(child) {
                    add(grandchild, cost + first.cost[words.letter(grandchild)], at: index)
                }
            }
        }
    }

    @inline(__always) private func add(_ node: Int, _ cost: Float, at index: Int) {
        guard cost < Self.costLimit else { return }
        if let place = table.place(of: Int32(node), orSet: lists[index].count) {
            if cost < lists[index][place].cost { lists[index][place].cost = cost }
        } else if lists[index].count < NodeTable.most {
            lists[index].append(State(node: Int32(node), cost: cost))
        }
    }

    private func keepBest(in index: Int) {
        guard lists[index].count > width else { return }
        lists[index].sort { value($0) > value($1) }
        lists[index].removeLast(lists[index].count - width)
    }

    /// The commonest words below a node, by always opening the most promising branch.
    private func addLonger(than state: State, previous: WordList.Previous, to found: inout [Reading]) {
        var open: [(node: Int, depth: Int)] = words.children(Int(state.node)).map { ($0, 1) }
        var opened = 0, taken = 0
        while opened < 60, taken < 6,
              let index = open.indices.max(by: { words.bestShare(open[$0].node) < words.bestShare(open[$1].node) }) {
            let (node, depth) = open.remove(at: index)
            opened += 1
            for word in words.words(at: node) where !words.isHidden(word) {
                var longer = reading(word, cost: state.cost, previous: previous)
                longer.score -= Float(depth) * Self.perLetterToCome
                longer.isLonger = true
                found.append(longer)
                taken += 1
            }
            open.append(contentsOf: words.children(node).map { ($0, depth + 1) })
        }
    }

    // MARK: Against one word

    /// A quick look at the first letters: an address book has thousands of names.
    private static func couldBegin(_ letters: [Int], _ taps: [Tap]) -> Bool {
        if taps[0].cost[letters[0]] < far { return true }
        return taps[0].cost[letters[1]] < near || taps.count > 1 && taps[1].cost[letters[0]] < near
    }

    /// The same costs for a word that is not in the tree, or nil when it is too far away.
    static func cost(of letters: [Int], taps: [Tap], goingOn: Bool) -> Float? {
        let spare = letters.count - taps.count
        guard spare >= -2, goingOn || spare <= 2 else { return nil }
        let columns = letters.count + 1
        // This runs for every name in Contacts at every key, so it takes no memory from the heap.
        // A row holds what i taps cost for the first j letters. Only the last two are needed.
        let end = withUnsafeTemporaryAllocation(of: Float.self, capacity: 3 * columns) { rows in
            var (row, last, beforeLast) = (0, columns, 2 * columns)
            var lastIsNear = true
            rows[0] = 0
            for j in 1..<columns { rows[j] = rows[j - 1] + missedLetter }
            for i in 1...taps.count {
                (row, last, beforeLast) = (beforeLast, row, last)
                let tap = taps[i - 1]
                rows[row] = rows[last] + extraTap
                var isNear = rows[row] < costLimit
                for j in 1..<columns {
                    let letter = letters[j - 1]
                    let isDouble = j > 1 && letters[j - 2] == letter
                    var cost = rows[last + j - 1] + tap.cost[letter]
                    cost = min(cost, rows[row + j - 1] + (isDouble ? doubled : missedLetter))
                    cost = min(cost, rows[last + j] + (tap.letter == letter ? doubled : extraTap))
                    if i > 1, j > 1 {
                        cost = min(cost, rows[beforeLast + j - 2] + swapped + taps[i - 2].cost[letter] + tap.cost[letters[j - 2]])
                    }
                    rows[row + j] = cost
                    if cost < costLimit { isNear = true }
                }
                // Costs only grow, and a swap reaches back two rows.
                guard isNear || lastIsNear else { return costLimit }
                lastIsNear = isNear
            }
            return goingOn && spare > 0 ? rows[(row + taps.count)..<(row + columns)].min()! : rows[row + letters.count]
        }
        return end < costLimit ? end : nil
    }
}
