import Foundation
import Testing
@testable import Onset

@Suite struct EmojiDeskTests {
    private let memory = EmojiMemory(UserDefaults(suiteName: "desk-\(UUID())")!)
    private var loads = 0

    private func desk() -> EmojiDesk {
        EmojiDesk(memory: memory) {
            EmojiList("# People\n👋\t6\t1\twaving hand\thello wave\n😂\t6\t-\tface with tears of joy\tlol\n# Food\n🍕\t6\t-\tpizza\tcheese slice\n")
        }
    }

    private func type(_ text: String, into desk: EmojiDesk) {
        for letter in text { #expect(desk.take(letter == " " ? .space : .character(String(letter), candidates: [:]))) }
    }

    @Test func theKeysWriteTheSearchAndNotTheText() {
        let desk = desk()
        #expect(!desk.take(.character("a", candidates: [:])))
        desk.open()
        #expect(!desk.take(.deleteCharacter))
        desk.openSearch()
        #expect(desk.found.map(\.text).contains("😂"))
        type("Pizz", into: desk)
        #expect(desk.query == "pizz" && desk.found.map(\.text) == ["🍕"])
        _ = desk.take(.deleteCharacter)
        #expect(desk.query == "piz")
        type(" slice", into: desk)
        _ = desk.take(.deleteWord)
        #expect(desk.query == "piz ")
        // 123 still changes the keys, return ends the search.
        #expect(!desk.take(.show(.numbers)))
        #expect(desk.take(.returnKey) && desk.place == .panel && desk.query.isEmpty)
    }

    @Test func aChosenEmojiGoesToTheTextAndIsRemembered() {
        let desk = desk()
        var typed = ""
        desk.onChoose = { typed += $0 }
        desk.open()
        desk.choose(desk.list.groups[1].items[0])
        desk.choose(desk.list.groups[0].items[0], tone: 4)
        desk.choose(desk.list.groups[0].items[0])
        #expect(typed == "🍕👋🏿👋🏿")
        #expect(desk.recent.prefix(2).map(\.text) == ["👋🏿", "🍕"])
        // Its tone stands: the row of recent ones shows what was sent.
        #expect(desk.shown(desk.recent[0]) == "👋🏿")
    }

    @Test func whatGoesIntoAPasswordIsNotRemembered() {
        let desk = desk()
        desk.isPrivate = { true }
        desk.choose(desk.list.groups[1].items[0])
        #expect(!desk.recent.map(\.text).contains("🍕") || EmojiMemory.starters.contains("🍕"))
        var typed = ""
        desk.onChoose = { typed += $0 }
        let hand = desk.list.groups[0].items[0]
        desk.choose(hand, tone: 4)
        #expect(typed == "👋🏿" && desk.shown(hand) == "👋", "typed as chosen, and yellow again after it")
    }
}
