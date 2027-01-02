#if os(macOS)
import CoreML
import Foundation
import Testing
@testable import Onset

/// The model of the repository, compiled as Xcode does it for the app.
nonisolated enum TestModel {
    static let file: URL? = {
        let source = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../Model/SpeakerVoice.mlpackage")
        return try? MLModel.compileModel(at: source.standardized)
    }()

    static func load() -> SpeakerModel? { SpeakerModel(file, folder: FileManager.default.temporaryDirectory) }
}

/// The real model and the Mac's own voices: Samantha is the user. Ralph is the one who
/// should not be written: most of the others sound too much like Samantha to the model.
struct OwnVoiceTests {
    static let first = "I would like to move our meeting to the afternoon, because the morning is full of calls."
    static let second = "Please send the new plan to everybody in the team, and ask them to read it before Friday."
    static let other = "The weather tomorrow will be cloudy with a little rain in the north of the country."

    static func say(_ text: String, _ voice: String = "Samantha", softer decibels: Float = 0) async throws -> Samples {
        try await SpokenClip.say(text, voice: voice).map { $0 * pow(10, -decibels / 20) }
    }
    static let pause = Samples(repeating: 0, count: 8_000)
    /// A room is never silent.
    static func inARoom(_ sound: Samples) -> Samples {
        var generator = SystemRandomNumberGenerator()
        return sound.map { $0 + Float.random(in: -0.0005...0.0005, using: &generator) }
    }

    /// Ralph, as he sounds from the other side of a room.
    static func farAway(_ text: String, softer decibels: Float = 14) async throws -> Samples {
        let sound = try await say(text, "Ralph")
        // Three walls, each with its own way there and back.
        var echoing = sound
        for (way, strength) in [(367, 0.6), (853, 0.55), (1_571, 0.5)] as [(Int, Float)] {
            for index in way..<echoing.count { echoing[index] += strength * echoing[index - way] * 0.5 }
        }
        func power(_ sound: Samples) -> Float { sound.reduce(0) { $0 + $1 * $1 } }
        let gain = (power(sound) / power(echoing)).squareRoot() * pow(10, -decibels / 20)
        return echoing.map { $0 * gain }
    }

    static func onlyVoice(_ sound: Samples) async -> Voiceprint? {
        let listener = VoiceListener(known: [], load: { TestModel.load() })
        _ = await listener.hear(inARoom(sound))
        return await listener.onlyVoice()
    }
    static func user() async throws -> [Voiceprint] {
        [try #require(await onlyVoice(say(first))), try #require(await onlyVoice(say(second)))]
    }
    static func others(_ sound: Samples, known: [Voiceprint], isMissing: Bool = false) async -> [Range<Int>] {
        let listener = VoiceListener(known: known, load: { isMissing ? nil : TestModel.load() })
        let sound = inARoom(sound)
        for start in stride(from: 0, to: sound.count, by: 800) {
            _ = await listener.hear(Samples(sound[start..<min(start + 800, sound.count)]))
        }
        return await listener.finish(by: .now + .seconds(5)).others
    }

    @Test func somebodyFartherAwayIsFoundBetweenTheWordsOfTheUser() async throws {
        let (before, other, after) = try await (Self.say(Self.second), Self.farAway(Self.other), Self.say(Self.first))
        let found = await Self.others(before + Self.pause + other + Self.pause + after, known: try Self.user())
        let start = (before.count + Self.pause.count) / 160, end = start + other.count / 160
        #expect(found.map(\.count).reduce(0, +) > (end - start) / 2, "\(found)")
        #expect(found.allSatisfy { $0.lowerBound >= start - 15 && $0.upperBound <= end + 15 }, "\(found) is not in \(start)..<\(end)")
    }

    /// Everything here is a doubt, and keeps every word.
    @Test func everyDoubtKeepsEverybody() async throws {
        let user = try await Self.user()
        let (loud, soft) = try await (Self.say(Self.second), Self.say(Self.first, softer: 18))
        #expect(await Self.others(loud + Self.pause + soft, known: user).isEmpty, "the user got quiet")

        let far = try await Self.farAway(Self.other)
        let both = loud + Self.pause + far
        #expect(await Self.others(both, known: []).isEmpty, "nobody is known")
        #expect(await Self.others(both, known: [user[0]]).isEmpty, "one dictation is not enough")
        #expect(await Self.others(both, known: user, isMissing: true).isEmpty, "the model is missing")
        #expect(await Self.others(far, known: user).isEmpty, "one voice alone")
        let near = try await Self.say(Self.other, "Ralph", softer: 2)
        #expect(await Self.others(loud + Self.pause + near, known: user).isEmpty, "two about as loud")
        let stranger = try await Self.say(Self.other, "Ralph")
        #expect(await Self.others(stranger + Self.pause + soft, known: user).isEmpty, "the loudest is not the user")
    }

    @Test func aVoiceIsLearnedOnlyFromSomebodyWhoDictatesAlone() async throws {
        let (user, other) = try await (Self.say(Self.first), Self.say(Self.other, "Ralph"))
        #expect(await Self.onlyVoice(user) != nil)
        #expect(await Self.onlyVoice(user + Self.pause + other) == nil)
        #expect(await Self.onlyVoice(user + Self.pause + other.map { $0 * 0.2 }) == nil)
        #expect(await Self.onlyVoice(Samples(user.prefix(24_000))) == nil, "too short")
    }
}

struct VoiceVerdictTests {
    private func heard(_ words: [(String, Double, Double)], open: Int = 0) -> HeardWords {
        var heard = HeardWords()
        let pieces = words.map { HeardWords.Piece(text: $0.0, time: $0.1...$0.2) }
        heard.settledPieces = Array(pieces.dropLast(open))
        heard.openPieces = Array(pieces.suffix(open))
        return heard
    }
    /// The user talks up to 2 s and from 6 s on, somebody else from 3 to 5 s.
    private func verdict(others: [Range<Int>] = [300..<500]) -> VoiceVerdict {
        let user = (0..<800).map { $0 < 200 || $0 >= 600 }
        let talks = (0..<800).map { frame in frame < 200 || others.contains { $0.contains(frame) } || frame >= 600 }
        return VoiceVerdict(others: others, user: user, talks: talks)
    }

    @Test func theWordsOfOthersGoAndTheSentenceStillEnds() {
        let words = heard([("Call", 0.5, 1), (" Anna,", 1, 3), (" who", 3, 3.4), (" wants", 3.4, 4), (" tea?", 4, 6), (" Then", 6, 6.5), (" stop", 6.5, 7)], open: 1)
        let left = verdict().words(words)
        #expect(left.text == "Call Anna. Then stop")
        #expect(left.open == " stop")
    }

    @Test(arguments: [
        // Right after the user, without a pause.
        [("Call", 0.5, 1), (" Anna", 1, 2.1), (" now", 2.1, 2.5)],
        // It reaches into the voice of the user.
        [("Call", 0.5, 1), (" asparagus", 4.5, 6.6)],
        // Just before the user.
        [("Well", 5.5, 5.9), (" then", 6, 6.5)],
    ] as [[(String, Double, Double)]])
    func aWordThatMayBeTheUsersStays(_ words: [(String, Double, Double)]) {
        #expect(verdict(others: [205..<590]).words(heard(words)) == heard(words))
    }

    @Test func wordsWithoutATimeAndAnEmptyRestStay() {
        #expect(verdict().words(HeardWords(settled: "all of it")).text == "all of it")
        let others = heard([("who", 3.1, 3.4), (" wants", 3.4, 4)])
        #expect(verdict().words(others) == others)
    }
}

struct VoiceprintsTests {
    private let prints = Voiceprints(file: FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).json"))

    @Test func theLastSixAreKeptInNoBackupAndAllAreForgotten() throws {
        defer { prints.forget() }
        for number in 0..<8 { prints.add([Float(number)]) }
        #expect(prints.load() == (2..<8).map { [Float($0)] })
        #expect(try prints.file.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true)
        prints.forget()
        #expect(prints.load().isEmpty && !FileManager.default.fileExists(atPath: prints.file.path))
    }

    @Test func aTelevisionThatTalksAloneIsNotLearned() {
        defer { prints.forget() }
        let (user, television): ([Float], [Float]) = ([1, 0], [0, 1])
        prints.add(television)
        prints.add(user)
        #expect(prints.load() == [user], "the first two are not alike")
        prints.add(user)
        for _ in 0..<6 { prints.add(television) }
        #expect(prints.load() == [user, user])
    }
}
#endif
