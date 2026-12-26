import Foundation
import Testing
@testable import Onset

@Suite struct EmojiListTests {
    private static let file = try! String(
        contentsOf: URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../../Keyboard/Keys/emoji.txt"),
        encoding: .utf8)
    private let list = EmojiList(EmojiListTests.file)

    @Test func theGroupsStandAsOnApplesKeyboard() {
        #expect(list.groups.map(\.title) == [
            "Smileys & People", "Animals & Nature", "Food & Drink", "Activity", "Travel & Places", "Objects", "Symbols", "Flags",
        ])
        #expect(list.groups[0].items[0].text == "😀")
        #expect(list.groups.flatMap(\.items).count > 1900)
    }

    @Test func skinTonesMakeOneCharacter() {
        func toned(_ text: String) -> [String] { list.plain(text)!.toned }
        #expect(toned("👋") == ["👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"])
        // The mark for a coloured picture goes.
        #expect(toned("✌️")[4].unicodeScalars.map(\.value) == [0x270C, 0x1F3FF])
        #expect(toned("👨‍❤️‍👨")[0] == "👨🏻‍❤️‍👨🏻")
        #expect(toned("😀").isEmpty)
        #expect(list.groups.flatMap(\.items).flatMap(\.toned).allSatisfy { $0.count == 1 })
    }

    @Test func everyEmojiIsFoundInEveryTone() {
        let all = list.groups.flatMap(\.items)
        let found = list.plain(all.flatMap { [$0.text] + $0.toned })
        for emoji in all {
            #expect(([emoji.text] + emoji.toned).allSatisfy { found[$0]?.text == emoji.text })
        }
        #expect(list.plain(["😀", "no emoji"]).keys.sorted() == ["😀"])
    }

    @Test func searchFindsByNameAndByOtherWords() {
        func first(_ text: String) -> [String] { list.found(for: text).prefix(8).map(\.text) }
        #expect(first("dog").contains("🐶"))
        #expect(first("pizza").first == "🍕")
        #expect(first("lol").contains("😂"))
        #expect(first("red heart").first == "❤️")
        #expect(first("thumbs up").first == "👍")
        #expect(first("canada").first == "🇨🇦")
        #expect(first("bir").contains("🎂") || first("birthday").contains("🎂"))
        #expect(first("  ").isEmpty && first("qqqq").isEmpty)
    }

    @Test func anOlderIPhoneIsNotShownBoxes() {
        let newest = EmojiListTests.file.split(separator: "\n").first { $0.contains("\t180\t") }!.split(separator: "\t")[0]
        var asked = 0
        let old = EmojiList(EmojiListTests.file) { asked += 1; return $0 != newest }
        #expect(!old.groups.flatMap(\.items).contains { $0.text == newest })
        #expect(asked < 25)
    }

    @Test func recentOnesComeFirstAndKeepTheirTone() {
        let store = UserDefaults(suiteName: "emoji-\(UUID())")!, memory = EmojiMemory(store)
        #expect(memory.recent == EmojiMemory.starters)
        memory.use("🐶"); memory.use("🍕"); memory.use("🐶")
        #expect(memory.recent.prefix(3) == ["🐶", "🍕", "😂"])
        for emoji in list.groups[1].items.prefix(60) { memory.use(emoji.text) }
        #expect(memory.recent.count == EmojiMemory.most)

        let wave = list.plain("👋🏿")!
        #expect(wave.text == "👋" && memory.tone(of: wave) == "👋")
        memory.choose(tone: 2, of: wave)
        #expect(memory.tone(of: wave) == "👋🏽")
        memory.choose(tone: nil, of: wave)
        #expect(memory.tone(of: wave) == "👋")
    }
}
