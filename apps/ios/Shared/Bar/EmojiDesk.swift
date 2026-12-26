import Foundation
import Observation

/// The emoji in the place of the keys: whether they are open, what is searched for, what was found.
/// The bar shows the search, the keyboard draws the panel.
@Observable
final class EmojiDesk {
    enum Place { case away, panel, search }
    private(set) var place = Place.away
    private(set) var query = ""
    /// What the query finds. Without one, the emoji used last.
    private(set) var found: [Emoji] = []

    /// A chosen emoji, for the text field.
    @ObservationIgnored var onChoose: (String) -> Void = { _ in }
    /// Asked at each emoji: what goes into a password is not remembered.
    @ObservationIgnored var isPrivate: () -> Bool = { false }
    @ObservationIgnored let memory: EmojiMemory
    @ObservationIgnored private let load: () -> EmojiList
    @ObservationIgnored private var loaded: EmojiList?

    init(memory: EmojiMemory = EmojiMemory(), load: @escaping () -> EmojiList) {
        (self.memory, self.load) = (memory, load)
    }

    var list: EmojiList {
        if let loaded { return loaded }
        let list = load()
        loaded = list
        return list
    }

    func open() { move(to: .panel) }
    func openSearch() { move(to: .search) }
    func close() { move(to: .away) }
    /// The keyboard is gone, or iOS is short of memory.
    func release() {
        close()
        loaded = nil
    }

    private func move(to place: Place) {
        self.place = place
        query = ""
        find()
    }

    /// While the search is open the keys write into it. False for what it has no use for.
    func take(_ event: KeyEvent) -> Bool {
        guard place == .search else { return false }
        switch event {
        case .character(let text, _): query += text.lowercased()
        case .space: if !query.isEmpty { query += " " }
        case .deleteCharacter: _ = query.popLast()
        case .deleteWord: query = String(query.dropLast(while: { $0 == " " }).reversed().drop { $0 != " " }.reversed())
        case .returnKey, .emoji: open()
        case .show, .resize: return false
        case .swipe, .shift, .moveCursor, .moveLines: break
        }
        find()
        return true
    }

    private func find() {
        found = switch place {
        case .away, .panel: []
        case .search: query.isEmpty ? recent : list.found(for: query)
        }
    }

    /// The first group of the panel.
    var recent: [Emoji] {
        let plain = list.plain(memory.recent)
        return memory.recent.compactMap { text in
            plain[text].map { $0.text == text ? $0 : Emoji(text: text, tones: .none, name: $0.name, words: $0.words) }
        }
    }

    /// As it stands in the panel: in the skin tone chosen last.
    func shown(_ emoji: Emoji) -> String { memory.tone(of: emoji) }

    func choose(_ emoji: Emoji) { write(shown(emoji)) }

    func choose(_ emoji: Emoji, tone: Int?) {
        if isPrivate() { return write(tone.map(emoji.inTone) ?? emoji.text) }
        memory.choose(tone: tone, of: emoji)
        write(shown(emoji))
        find()
    }

    /// As it is, tone and all.
    func write(_ text: String) {
        if !isPrivate() { memory.use(text) }
        onChoose(text)
    }
}

private extension String {
    /// Without the characters at the end that match.
    func dropLast(while matches: (Character) -> Bool) -> Substring {
        var rest = self[...]
        while let last = rest.last, matches(last) { rest.removeLast() }
        return rest
    }
}
