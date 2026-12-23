import Foundation

/// The English words the keyboard knows, how common each is, and which word tends to follow which.
///
/// The file is mapped, not read, so its pages cost no memory of ours and only what a lookup
/// touches is loaded. `scripts/ios-words/build.py` writes it: a header with the section offsets,
/// then a letter tree in breadth-first order (the children of a node stand next to each other),
/// the words, their shares and the word pairs. All numbers are little-endian.
nonisolated final class WordList: Sendable {
    static let root = 0
    let wordCount: Int

    private let data: Data
    // Immutable for the life of `data`, which keeps the mapping alive.
    nonisolated(unsafe) private let nodes: UnsafePointer<UInt32>
    nonisolated(unsafe) private let textStarts: UnsafePointer<UInt32>
    nonisolated(unsafe) private let text: UnsafePointer<UInt8>
    nonisolated(unsafe) private let shares: UnsafePointer<UInt8>
    nonisolated(unsafe) private let hidden: UnsafePointer<UInt8>
    nonisolated(unsafe) private let pairStarts: UnsafePointer<UInt32>
    nonisolated(unsafe) private let pairs: UnsafePointer<UInt32>
    nonisolated(unsafe) private let leftovers: UnsafePointer<UInt8>

    enum Problem: Error { case notAWordFile }

    init(contentsOf url: URL) throws {
        // The keyboard may be asked for a word in any second of its life. `mappedIfSafe` copies
        // only when the file lives on a removable volume, which a bundle never does.
        let data = try Data(contentsOf: url, options: .mappedIfSafe)
        let header = 13
        guard data.count > header * 4, data.prefix(4) == Data("ONWD".utf8) else { throw Problem.notAWordFile }
        let base = data.withUnsafeBytes { $0.baseAddress! }
        let numbers = base.assumingMemoryBound(to: UInt32.self)
        guard numbers[1] == 1, (5..<header).allSatisfy({ Int(numbers[$0]) <= data.count }) else {
            throw Problem.notAWordFile
        }
        func section<T>(_ index: Int, as type: T.Type) -> UnsafePointer<T> {
            (base + Int(numbers[5 + index])).assumingMemoryBound(to: T.self)
        }
        self.data = data
        wordCount = Int(numbers[3])
        nodes = section(0, as: UInt32.self)
        textStarts = section(1, as: UInt32.self)
        text = section(2, as: UInt8.self)
        shares = section(3, as: UInt8.self)
        hidden = section(4, as: UInt8.self)
        pairStarts = section(5, as: UInt32.self)
        pairs = section(6, as: UInt32.self)
        leftovers = section(7, as: UInt8.self)
    }

    // MARK: Letters

    /// The letter that leads to a node, 0 for a; -1 at the root.
    @inline(__always) func letter(_ node: Int) -> Int { Int(nodes[node * 2] >> 27) - 1 }
    @inline(__always) func bestShare(_ node: Int) -> UInt8 { UInt8(nodes[node * 2 + 1] >> 24) }
    @inline(__always) func children(_ node: Int) -> Range<Int> {
        let packed = nodes[node * 2]
        let first = Int(packed & 0x3F_FFFF)
        return first..<first + Int(packed >> 22 & 31)
    }
    @inline(__always) func words(at node: Int) -> Range<Int> {
        let packed = nodes[node * 2 + 1]
        let first = Int(packed & 0xF_FFFF)
        return first..<first + Int(packed >> 20 & 15)
    }

    func child(of node: Int, letter wanted: Int) -> Int? {
        children(node).first { letter($0) == wanted }
    }

    /// The node reached by typing `letters` (0 for a).
    func node(for letters: some Sequence<Int>) -> Int? {
        var node = Self.root
        for letter in letters {
            guard let next = child(of: node, letter: letter) else { return nil }
            node = next
        }
        return node
    }

    // MARK: Words

    func text(of word: Int) -> String {
        let start = Int(textStarts[word]), end = Int(textStarts[word + 1])
        return String(decoding: UnsafeBufferPointer(start: text + start, count: end - start), as: UTF8.self)
    }

    /// Slurs and abuse: known, so they are left alone when typed, and never offered.
    func isHidden(_ word: Int) -> Bool { hidden[word] != 0 }

    /// The words typed with the same letters as `text`, whatever its capitals and apostrophes.
    func words(spelledLike text: some StringProtocol) -> Range<Int> {
        guard let letters = Letters.of(text), let node = node(for: letters) else { return 0..<0 }
        return words(at: node)
    }

    /// The word written exactly like `text`, or else the same but for its capitals.
    func word(_ text: some StringProtocol) -> Int? {
        let wanted = Letters.straightened(text)
        let same = words(spelledLike: text)
        return same.first { self.text(of: $0) == wanted }
            ?? same.first { self.text(of: $0).lowercased() == wanted.lowercased() }
    }

    // MARK: How likely

    /// Natural logarithm of how large a part of all text this word is.
    @inline(__always) func logShare(_ word: Int) -> Float { Self.log(shares[word]) }

    /// What a node promises before its word is complete.
    @inline(__always) func logBestShare(_ node: Int) -> Float { Self.log(bestShare(node)) }

    /// Natural logarithm of how likely `word` is after `previous`.
    func logLikelihood(of word: Int, after previous: Previous) -> Float {
        guard let row = row(of: previous) else { return logShare(word) }
        var low = Int(pairStarts[row]), high = Int(pairStarts[row + 1])
        while low < high {
            let middle = (low + high) / 2
            let found = Int(pairs[middle] & 0xF_FFFF)
            if found == word { return Self.log(UInt8(truncatingIfNeeded: pairs[middle] >> 20)) }
            if found < word { low = middle + 1 } else { high = middle }
        }
        return logShare(word) + Self.log(leftovers[row])
    }

    /// The words that most often come next, best first.
    func followers(of previous: Previous, limit: Int) -> [Int] {
        guard let row = row(of: previous) else { return [] }
        let range = Int(pairStarts[row])..<Int(pairStarts[row + 1])
        return range.map { pairs[$0] }.sorted { $0 >> 20 > $1 >> 20 }
            .prefix(limit).map { Int($0 & 0xF_FFFF) }
    }

    /// What stands before the word being written.
    enum Previous: Equatable, Sendable {
        case word(Int)
        case sentenceStart
        case unknown
    }

    private func row(of previous: Previous) -> Int? {
        switch previous {
        case .word(let word): word
        case .sentenceStart: wordCount
        case .unknown: nil
        }
    }

    /// 255 is all text, and each step of 28.3 a tenth of the one above.
    @inline(__always) private static func log(_ share: UInt8) -> Float {
        (Float(share) - 255) * (2.302585 / 28.3)
    }
}

/// The letter keys behind a piece of text, as numbers from 0 for a.
nonisolated enum Letters {
    /// Nil when the text needs any other key. Accents and apostrophes are not keys.
    static func of(_ text: some StringProtocol) -> [Int]? {
        var letters: [Int] = []
        letters.reserveCapacity(text.utf8.count)
        for scalar in text.decomposedStringWithCanonicalMapping.unicodeScalars {
            switch scalar.value {
            case 97...122: letters.append(Int(scalar.value) - 97)
            case 65...90: letters.append(Int(scalar.value) - 65)
            case 0x27, 0x2019, 0x300...0x36F: continue
            default: return nil
            }
        }
        return letters.isEmpty ? nil : letters
    }

    static func hasAccent(_ text: some StringProtocol) -> Bool {
        text.decomposedStringWithCanonicalMapping.unicodeScalars.contains { (0x300...0x36F).contains($0.value) }
    }

    /// As a finger draws them: two equal letters in a row are one.
    static func merged(_ letters: [Int]) -> [Int] {
        letters.enumerated().filter { $0.offset == 0 || letters[$0.offset - 1] != $0.element }.map(\.element)
    }

    /// The word list writes every apostrophe as ’.
    static func straightened(_ text: some StringProtocol) -> String {
        text.replacingOccurrences(of: "'", with: "’")
    }

    static func character(_ letter: Int) -> String { String(UnicodeScalar(UInt8(97 + letter))) }
}
