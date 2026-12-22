import Foundation

/// Walks the word list along what the swipe model saw, keeping the most promising beginnings.
///
/// This is the usual prefix search for models that may say "between letters": every beginning
/// carries how likely it is with its last letter still under the finger and with the finger past
/// it. Two equal letters in a row look like one to a finger, so a word with "ll" is reached at the
/// same time as the one with "l", and how common the words are decides.
nonisolated final class WordBeam {
    struct Beginning {
        var node: Int32
        var held: Float
        var passed: Float
        var total: Float { held + passed }
    }

    /// How many beginnings stay alive. More changes nothing measurable.
    static let width = 160
    /// How much a word’s share in ordinary text counts against the shape.
    static let shareWeight: Float = 0.6

    private let words: WordList
    private let promise: [Float]
    private var now: [Beginning] = []
    private var next: [Beginning] = []
    private var places = NodeTable()
    private var counts = [Int](repeating: 0, count: 48)
    /// Logarithm of what the running numbers were divided by.
    private(set) var scale: Float = 0

    init(words: WordList) {
        self.words = words
        promise = (0...255).map { exp((Float($0) - 255) * (2.302585 / 28.3) * Self.shareWeight) }
        now.reserveCapacity(4096)
        next.reserveCapacity(4096)
    }

    /// The beginnings still alive after all frames, in no order.
    func run(_ chances: [Float], frames: Int) -> [Beginning] {
        now.removeAll(keepingCapacity: true)
        now.append(Beginning(node: Int32(WordList.root), held: 0, passed: 1))
        scale = 0
        chances.withUnsafeBufferPointer { all in
            for frame in 0..<frames {
                step(UnsafeBufferPointer(rebasing: all[frame * SwipeModel.outputs..<(frame + 1) * SwipeModel.outputs]))
            }
        }
        return now
    }

    private func step(_ chance: UnsafeBufferPointer<Float>) {
        next.removeAll(keepingCapacity: true)
        let between = chance[SwipeModel.between]
        for beginning in now {
            let node = Int(beginning.node)
            let letter = words.letter(node)
            let total = beginning.total
            let place = place(of: beginning.node)
            next[place].passed += total * between
            if letter >= 0 { next[place].held += beginning.held * chance[letter] }

            var parent = node
            while true {
                var twin = -1
                for child in words.children(parent) {
                    let letter = words.letter(child)
                    if letter == words.letter(parent) { twin = child; continue }
                    let reached = total * chance[letter]
                    // Far below anything that could still win.
                    if reached < 1e-9 { continue }
                    next[self.place(of: Int32(child))].held += reached
                }
                guard twin >= 0 else { break }
                parent = twin
            }
        }
        prune()
        swap(&now, &next)
    }

    @inline(__always) private func place(of node: Int32) -> Int {
        if let place = places.place(of: node, orSet: next.count) { return place }
        next.append(Beginning(node: node, held: 0, passed: 0))
        return next.count - 1
    }

    /// Keeps the best `width`, judged by shape and by the most common word each can become.
    private func prune() {
        places.clear()
        var best: Float = 0, bestTotal: Float = 0
        for beginning in next {
            best = max(best, worth(beginning))
            bestTotal = max(bestTotal, beginning.total)
        }
        guard best > 0 else { return }
        var limit = best * 1e-7
        if next.count > Self.width {
            // Count by half powers of two below the best; exact order does not matter.
            for index in counts.indices { counts[index] = 0 }
            for beginning in next {
                counts[min(47, Int(2 * log2(best / max(worth(beginning), best * 1e-7))))] += 1
            }
            var kept = 0, step = 0
            while step < 47, kept + counts[step] <= Self.width { kept += counts[step]; step += 1 }
            limit = max(limit, best * exp2(-Float(max(step, 1)) / 2))
        }
        let factor = 1 / bestTotal
        var count = 0
        for index in next.indices where worth(next[index]) >= limit {
            next[count] = Beginning(node: next[index].node, held: next[index].held * factor,
                                    passed: next[index].passed * factor)
            count += 1
        }
        next.removeLast(next.count - count)
        scale += log(bestTotal)
    }

    @inline(__always) private func worth(_ beginning: Beginning) -> Float {
        beginning.total * promise[Int(words.bestShare(Int(beginning.node)))]
    }
}
