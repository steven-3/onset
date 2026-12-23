import Foundation
import OnsetText
import Testing
@testable import Onset

struct LibraryTests {
    let scratch = Scratch()
    var library: Library { scratch.library }

    @Test func showsWhatTheKeyboardSavedNewestFirst() async throws {
        try scratch.keyboardSaves("older", daysAgo: 1)
        try scratch.keyboardSaves("newer")
        #expect(!library.isLoaded)
        await library.refresh(keepDays: nil)
        #expect(library.dictations.map(\.text) == ["newer", "older"])
        #expect(library.isLoaded)
    }

    @Test func comingBackShowsWhatChangedInBetween() async throws {
        var first = try scratch.keyboardSaves("first", daysAgo: 1)
        let gone = try scratch.keyboardSaves("gone")
        await library.refresh(keepDays: nil)

        first.delivered = false
        try await Task.sleep(for: .milliseconds(20))
        try scratch.history.save(first)
        try scratch.history.delete(gone.id)
        try scratch.keyboardSaves("second")
        await library.refresh(keepDays: nil)
        #expect(library.dictations.map(\.text) == ["second", "first"])
        #expect(library.dictations.last?.delivered == false)
    }

    @Test func oldDictationsGoWhenTheirTimeIsUp() async throws {
        try scratch.keyboardSaves("old", daysAgo: 8)
        try scratch.keyboardSaves("fresh", daysAgo: 6)
        await library.refresh(keepDays: nil)
        #expect(library.count(olderThan: 7) == 1)
        #expect(library.count(olderThan: nil) == 0)
        #expect(library.dictations.count == 2)
        await library.refresh(keepDays: 7)
        #expect(library.dictations.map(\.text) == ["fresh"])
        #expect(scratch.history.all().map(\.text) == ["fresh"])
    }

    @Test(arguments: [(age: 61.0, stays: false), (age: 5, stays: true)])
    func theAppDeletesWhatAStoppedKeyboardCouldNot(age: Double, stays: Bool) async throws {
        let file = scratch.folder.appending(path: "Link/draft.json")
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try #"{"id":"\#(UUID().uuidString)","text":"see you","at":\#(LinkClock.now - age)}"#
            .write(to: file, atomically: true, encoding: .utf8)
        await library.refresh(keepDays: nil)
        #expect(FileManager.default.fileExists(atPath: file.path) == stays)
    }

    @Test func whatTheUserDoesWhileTheFolderIsReadCounts() async throws {
        for index in 0..<200 { try scratch.keyboardSaves("row \(index)", daysAgo: 1) }
        // Often enough that the change falls between listing the folder and showing it.
        for round in 0..<40 {
            let refresh = Task { await library.refresh(keepDays: nil) }
            for _ in 0..<(round % 8) { await Task.yield() }
            let new = Dictation.sample("new \(round)")
            try library.save(new)
            await refresh.value
            #expect(library.dictations.first == new)

            let again = Task { await library.refresh(keepDays: nil) }
            for _ in 0..<(round % 8) { await Task.yield() }
            try library.delete(new)
            await again.value
            #expect(!library.dictations.contains(new))
        }
    }

    @Test func undoPutsADeletedDictationBackInItsPlace() async throws {
        try scratch.keyboardSaves("newest")
        let middle = try scratch.keyboardSaves("middle", daysAgo: 1)
        try scratch.keyboardSaves("oldest", daysAgo: 2)
        await library.refresh(keepDays: nil)
        try library.delete(middle)
        #expect(library.dictations.map(\.text) == ["newest", "oldest"])
        try library.save(middle)
        await library.refresh(keepDays: nil)
        #expect(library.dictations.map(\.text) == ["newest", "middle", "oldest"])
    }

    @Test func aFileThatCannotBeReadHidesNoOther() async throws {
        try scratch.keyboardSaves("good")
        try Data("{".utf8).write(to: scratch.history.folder.appending(path: "broken.json"))
        await library.refresh(keepDays: 1)
        #expect(library.dictations.map(\.text) == ["good"])
        #expect(FileManager.default.fileExists(atPath: scratch.history.folder.appending(path: "broken.json").path))
    }

    @Test func aCorrectedWordIsRememberedForTheNextDictation() throws {
        let correction = try #require(learnCorrection(
            inserted: "Ask castrol about it.", edited: "Ask Kestrel about it."))
        try library.learn(correction)
        let reopened = Library(
            history: scratch.history, vocabulary: Vocabulary(file: scratch.folder.appending(path: "vocabulary.json")))
        #expect(reopened.terms.map(\.term) == ["Kestrel"])
        let engine = TextEngine(vocabulary: reopened.terms, smartFormatting: true, language: "en-US")
        #expect(engine.clean(heard: "call castrol", mode: "clean").text.contains("Kestrel"))
    }

    @Test func correctingTheSameWordTwiceKeepsOneEntry() throws {
        try library.learn(Correction(heard: "castrol", term: "Kestrel"))
        try library.learn(Correction(heard: "kestral", term: "Kestrel"))
        try library.learn(Correction(heard: "Castrol", term: "Kestrel"))
        #expect(library.terms.count == 1)
        #expect(library.terms.first?.heardAs == ["kestral", "Castrol"])
    }

    @Test func aMishearingBelongsToTheWordItWasCorrectedToLast() throws {
        try library.learn(Correction(heard: "marlow", term: "Marlowe"))
        try library.learn(Correction(heard: "marlow", term: "Marlo"))
        #expect(library.terms.first { $0.term == "Marlowe" }?.heardAs == [])
        #expect(library.terms.first { $0.term == "Marlo" }?.heardAs == ["marlow"])
    }
}

struct HistoryDayTests {
    private let calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Europe/Berlin")!
        return calendar
    }()

    private func dictation(_ text: String, _ date: Date, heard: String = "") -> Dictation {
        Dictation(date: date, heard: heard, text: text, mode: "clean", seconds: 1, origin: .app, delivered: true)
    }

    @Test func daysAreNamedAsPeopleNameThem() {
        let now = calendar.date(from: DateComponents(year: 2026, month: 1, day: 2, hour: 0, minute: 30))!
        let days = HistoryDay.group([
            dictation("a", now), dictation("b", now - 3600), dictation("c", now - 86_400 * 3),
        ], now: now, calendar: calendar)
        #expect(days.map(\.title).prefix(2) == ["Today", "Yesterday"])
        #expect(days.last?.title.contains("2025") == true)
        #expect(days.map { $0.dictations.map(\.text) } == [["a"], ["b"], ["c"]])
    }

    @Test func searchFindsCleanAndSpokenWordsAndIgnoresAccents() {
        let now = Date()
        let all = [dictation("Meet at the café", now), dictation("At 2 PM", now, heard: "at two pm"), dictation("No", now)]
        let find = { HistoryDay.group(all, matching: $0).flatMap(\.dictations).map(\.text) }
        #expect(find("cafe") == ["Meet at the café"])
        #expect(find(" two ") == ["At 2 PM"])
        #expect(find("kestrel").isEmpty)
        #expect(find("  ").count == 3)
    }

    @Test(arguments: [(0.0, "0:00"), (8.9, "0:08"), (74, "1:14"), (600, "10:00")])
    func lengthReadsLikeAClock(_ seconds: Double, _ text: String) {
        #expect(Dictation.clock(seconds) == text)
    }
}
