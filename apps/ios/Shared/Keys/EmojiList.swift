import Foundation

/// An emoji with the words that find it.
struct Emoji: Equatable, Sendable {
    enum Tones: Character, Sendable {
        case none = "-"
        /// One follows the first character.
        case one = "1"
        /// Each person in it has one.
        case people = "*"
    }

    let text: String
    let tones: Tones
    let name: Substring
    let words: Substring

    /// The five skin tones, lightest first. Empty when it takes none.
    var toned: [String] { tones == .none ? [] : (0..<5).map { inTone($0) } }

    func inTone(_ tone: Int) -> String {
        let mark = Unicode.Scalar(0x1F3FB + UInt32(tone))!
        var made = String.UnicodeScalarView()
        for (index, scalar) in text.unicodeScalars.enumerated() {
            // The mark takes the place of the one that asks for a coloured picture.
            if index == 1, tones == .one, scalar.value == 0xFE0F { continue }
            made.append(scalar)
            if tones == .one ? index == 0 : tones == .people && Self.people.contains(scalar.value) { made.append(mark) }
        }
        return String(made)
    }

    private static let people: Set<UInt32> = [0x1F468, 0x1F469, 0x1F9D1]
}

/// Every emoji this iPhone can draw, in the order and the groups of Apple’s keyboard. Read from
/// `emoji.txt` when the panel first opens; `scripts/ios-words/emoji.py` makes that file.
struct EmojiList: Sendable {
    struct Group: Equatable, Sendable {
        let title: String
        let items: [Emoji]
    }

    let groups: [Group]

    /// `canDraw` is asked once for each version of the emoji standard: an iPhone that is not up to
    /// date lacks the newest ones and would show boxes.
    init(_ file: String, canDraw: (String) -> Bool = { _ in true }) {
        var groups: [Group] = [], title = "", items: [Emoji] = [], drawn: [Substring: Bool] = [:]
        func close() { if !items.isEmpty { groups.append(Group(title: title, items: items)) } }
        for line in file.split(separator: "\n") {
            if line.hasPrefix("# ") {
                close()
                (title, items) = (String(line.dropFirst(2)), [])
                continue
            }
            let parts = line.split(separator: "\t", omittingEmptySubsequences: false)
            guard parts.count == 5, let mark = parts[2].first, let tones = Emoji.Tones(rawValue: mark) else { continue }
            let isDrawn = drawn[parts[1]] ?? canDraw(String(parts[0]))
            drawn[parts[1]] = isDrawn
            if isDrawn { items.append(Emoji(text: String(parts[0]), tones: tones, name: parts[3], words: parts[4])) }
        }
        close()
        self.groups = groups
    }

    /// Emoji for what was typed: each word of it begins one of the emoji’s words. A name that begins
    /// with it comes first, then a whole word, then the rest.
    func found(for text: String, limit: Int = 60) -> [Emoji] {
        let asked = text.lowercased().split { !$0.isLetter && !$0.isNumber }
        guard !asked.isEmpty else { return [] }
        var ranked: [[Emoji]] = [[], [], [], []]
        for emoji in groups.lazy.flatMap(\.items) {
            var rank = 0
            for word in asked {
                guard let found = Self.rank(of: word, in: emoji) else { rank = 4; break }
                rank = max(rank, found)
            }
            if rank < 4 { ranked[rank].append(emoji) }
        }
        return Array(ranked.joined().prefix(limit))
    }

    /// The emoji as it stands in the list, for one with a skin tone too.
    func plain(_ text: String) -> Emoji? { plain([text])[text] }

    /// The same for several, in one walk through the list of about 1,900.
    func plain(_ texts: [String]) -> [String: Emoji] {
        var wanted = Dictionary(grouping: Set(texts), by: Self.bare), found: [String: Emoji] = [:]
        for emoji in groups.lazy.flatMap(\.items) {
            guard !wanted.isEmpty else { break }
            for text in wanted.removeValue(forKey: Self.bare(emoji.text)) ?? [] { found[text] = emoji }
        }
        return found
    }

    private static func bare(_ text: String) -> [UInt32] {
        text.unicodeScalars.map(\.value).filter { !(0x1F3FB...0x1F3FF).contains($0) && $0 != 0xFE0F }
    }

    private static func rank(of word: Substring, in emoji: Emoji) -> Int? {
        if emoji.name == word { return 0 }
        var best: Int?
        for (index, own) in emoji.name.split(separator: " ").enumerated() where own.hasPrefix(word) {
            best = min(best ?? 3, own == word ? (index == 0 ? 0 : 1) : 2)
        }
        for own in emoji.words.split(separator: " ") where own.hasPrefix(word) { best = min(best ?? 3, own == word ? 1 : 3) }
        return best
    }
}

/// The emoji used last, and the skin tones chosen. Both stay in the keyboard’s own settings on this
/// iPhone: no other app reads them, nor does Onset’s.
struct EmojiMemory {
    /// As many as Apple’s keyboard keeps in its first group.
    static let most = 40
    /// What a new iPhone has there, so that the first group is not empty on the first day.
    static let starters = [
        "😂", "❤️", "😍", "😒", "👌", "☺️", "😊", "😘", "😭", "😩", "💕", "😔", "😏", "😁", "😳",
        "👍", "✌️", "😉", "😌", "💁", "🙈", "😎", "🎶", "👀", "😑", "😴", "😄", "😜", "😋", "👏",
    ]

    private let store: UserDefaults
    init(_ store: UserDefaults = .standard) { self.store = store }

    var recent: [String] {
        let kept = store.stringArray(forKey: "recent_emoji") ?? []
        return Array((kept + Self.starters.filter { !kept.contains($0) }).prefix(max(kept.count, Self.starters.count)))
    }

    /// Newest first. Not in a private field: see `EmojiPanel`.
    func use(_ text: String) {
        let kept = store.stringArray(forKey: "recent_emoji") ?? []
        store.set(Array(([text] + kept.filter { $0 != text }).prefix(Self.most)), forKey: "recent_emoji")
    }

    func tone(of emoji: Emoji) -> String {
        guard emoji.tones != .none, let tone = (store.dictionary(forKey: "emoji_tones") as? [String: Int])?[emoji.text],
              (0..<5).contains(tone) else { return emoji.text }
        return emoji.inTone(tone)
    }

    /// The next tap types it the way it was chosen, as on Apple’s keyboard. Nil: yellow again.
    func choose(tone: Int?, of emoji: Emoji) {
        var tones = (store.dictionary(forKey: "emoji_tones") as? [String: Int]) ?? [:]
        tones[emoji.text] = tone
        store.set(tones, forKey: "emoji_tones")
    }
}
