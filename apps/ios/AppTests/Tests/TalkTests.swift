import Foundation
import Testing
@testable import Onset

struct TalkTests {
    let scratch = Scratch()
    let session = FakeSession()
    let clipboard = Clipboard()
    let talk: AppTalk

    final class Clipboard {
        var text: String?
        var works = true
        var savedBefore: [String] = []
    }

    init() {
        let (clipboard, history) = (clipboard, scratch.history)
        talk = AppTalk(.init(
            session: session, clean: { heard, mode in "\(mode):\(heard)" },
            copy: { text in
                clipboard.savedBefore = history.all().map(\.text)
                if clipboard.works { clipboard.text = text }
                return clipboard.works
            },
            tick: .milliseconds(2)), library: scratch.library, settings: scratch.settings)
        scratch.settings.mode = "clean"
    }

    private func say(_ heard: String, problem: ListeningProblem? = nil) {
        talk.start()
        session.words = HeardWords(settled: heard)
        session.end(DictationResult(
            heard: heard, text: heard.isEmpty ? "" : "clean:\(heard)", mode: "clean", seconds: 3, problem: problem))
    }

    @Test func theTextIsSavedThenCopied() {
        say("see you")
        #expect(talk.outcome?.shown == "clean:see you" && talk.outcome?.isCopied == true)
        #expect(clipboard.text == "clean:see you")
        #expect(clipboard.savedBefore == ["clean:see you"])
        #expect(scratch.history.all().first?.delivered == true)
        #expect(scratch.history.all().count == 1)
    }

    @Test func aClipboardThatFailsLeavesTheTextInHistoryAsUndelivered() {
        clipboard.works = false
        say("see you")
        #expect(talk.outcome?.isCopied == false)
        #expect(scratch.history.all().first?.delivered == false)
        clipboard.works = true
        talk.copyAgain()
        #expect(talk.outcome?.isCopied == true)
    }

    @Test func nothingIsSavedWhileHistoryIsOff() {
        scratch.settings.saveHistory = false
        say("see you")
        #expect(scratch.history.all().isEmpty)
        #expect(clipboard.text == "clean:see you")
    }

    @Test func theClipboardHoldsTheTextOnScreen() {
        say("see you")
        talk.toggleOriginal()
        #expect(talk.outcome?.shown == "see you" && clipboard.text == "see you")
        talk.toggleOriginal()
        #expect(talk.outcome?.shown == "clean:see you" && clipboard.text == "clean:see you")
    }

    @Test func anotherModeWritesTheSameWordsAgain() async {
        say("see you")
        talk.choose(mode: "prompt")
        #expect(await until { talk.outcome?.shown == "prompt:see you" })
        #expect(clipboard.text == "prompt:see you")
        #expect(scratch.history.all().map(\.text) == ["prompt:see you"])
        #expect(scratch.history.all().map(\.mode) == ["prompt"])
    }

    @Test func cancelledWordsCanComeBack() async throws {
        talk.start()
        session.words = HeardWords(settled: "see you")
        let cancelled = try #require(talk.cancel())
        #expect(!talk.isOpen && scratch.history.all().isEmpty && clipboard.text == nil)
        await talk.restore(cancelled)
        #expect(talk.isOpen && talk.outcome?.shown == "clean:see you")
        #expect(clipboard.text == "clean:see you")
    }

    /// A talk whose session says of each result which dictation it was, as the listener does.
    private func talkBesideAKeyboard(_ isForKeyboard: @escaping () -> Bool) -> AppTalk {
        let session = session
        return AppTalk(.init(
            session: session, running: { session.id },
            ended: { .init(id: session.id, delivered: !isForKeyboard(), isForKeyboard: isForKeyboard()) },
            clean: { heard, _ in heard }, copy: { _ in true },
            tick: .milliseconds(2)), library: scratch.library, settings: scratch.settings)
    }

    @Test(arguments: ["", "for the chat"])
    func whatTheKeyboardDictatesLeavesTheScreenAlone(_ heard: String) async throws {
        var isForKeyboard = false
        let talk = talkBesideAKeyboard { isForKeyboard }
        talk.start()
        session.end(DictationResult(heard: "mine", text: "Mine.", mode: "clean", seconds: 1))
        let mine = try #require(talk.outcome)

        isForKeyboard = true
        session.start(mode: "clean")
        session.end(DictationResult(heard: heard, text: heard, mode: "clean", seconds: 1))
        #expect(talk.outcome == mine && talk.problem == nil)

        // The Action Button is the user's next dictation in Onset.
        isForKeyboard = false
        session.start(mode: "clean")
        session.end(DictationResult(heard: "next", text: "Next.", mode: "clean", seconds: 1))
        #expect(talk.outcome?.shown == "Next.")
    }

    @Test func aKeyboardsDictationThatTheAppShowsEndsThereToo() {
        let talk = talkBesideAKeyboard { true }
        session.start(mode: "clean")
        talk.show()
        session.end(DictationResult(heard: "", text: "", mode: "clean", seconds: 1, problem: .interrupted))
        #expect(talk.problem == .interrupted)
    }

    @Test func aSessionThatKeepsTheWordsItselfIsNotDoubled() async throws {
        let session = session
        let talk = AppTalk(.init(
            session: session, running: { session.id },
            ended: { .init(id: session.id, delivered: true, isForKeyboard: false) }, clean: { heard, _ in heard },
            copy: { _ in Issue.record("copied twice"); return false }), library: scratch.library, settings: scratch.settings)
        talk.start()
        let id = session.id
        try scratch.history.save(Dictation(
            id: id, heard: "see you", text: "See you.", mode: "clean", seconds: 1, origin: .app, delivered: true))
        session.end(DictationResult(heard: "see you", text: "See you.", mode: "clean", seconds: 1))
        #expect(talk.outcome?.isCopied == true && talk.outcome?.dictation.id == id)
        #expect(scratch.history.all().count == 1)
        #expect(await until { scratch.library.dictations.map(\.id) == [id] })
    }

    @Test func aDictationStartedElsewhereCanBeShown() {
        talk.show()
        #expect(!talk.isOpen)
        session.start(mode: "clean")
        talk.show()
        #expect(talk.isOpen)
    }

    @Test func aDictationCancelledElsewhereLeavesNothingToShow() {
        talk.start()
        #expect(!talk.isOver)
        // The Cancel button of the Live Activity.
        _ = session.cancel()
        #expect(talk.isOver)
        talk.close()
        #expect(!talk.isOver && !talk.isOpen)

        say("see you")
        #expect(!talk.isOver)
        say("", problem: .microphoneDenied)
        #expect(!talk.isOver)
    }

    @Test func cancellingSilenceOffersNothing() {
        talk.start()
        #expect(talk.cancel() == nil)
    }

    @Test func aCallKeepsTheWordsAndSaysSo() {
        say("see you", problem: .interrupted)
        #expect(talk.outcome?.wasInterrupted == true && talk.problem == nil)
    }

    @Test(arguments: [(nil, ListeningProblem.silent), (.microphoneDenied, .microphoneDenied)] as [(ListeningProblem?, ListeningProblem)])
    func aDictationWithoutWordsSaysWhy(_ reason: ListeningProblem?, _ shown: ListeningProblem) {
        say("", problem: reason)
        #expect(talk.problem == shown && talk.isOpen && talk.outcome == nil)
        #expect(scratch.history.all().isEmpty)
        talk.start()
        #expect(talk.problem == nil)
    }

    @Test func silenceClosesTheMicrophone() async {
        session.final = DictationResult(heard: "", text: "", mode: "clean", seconds: 8)
        talk.start()
        session.seconds = 8
        #expect(await until { talk.problem == .silent })
        #expect(!session.isActive)
    }

    /// They talked at the last moment, or the recognizer was slow to load.
    @Test func wordsThatShowOnlyAfterEightSecondsAreKept() async {
        session.final = DictationResult(heard: "see you", text: "clean:see you", mode: "clean", seconds: 8)
        talk.start()
        session.seconds = 8
        #expect(await until { !session.isActive })
        #expect(talk.outcome?.shown == "clean:see you" && talk.problem == nil)
        #expect(clipboard.text == "clean:see you")
    }

    @Test func aLongPauseAfterWordsFinishesTheDictation() async {
        session.final = DictationResult(heard: "see you", text: "clean:see you", mode: "clean", seconds: 40)
        talk.start()
        session.words = HeardWords(settled: "see you")
        // Longer than any pause, whenever the watch first looked.
        #expect(await until {
            session.seconds += 10
            return talk.outcome?.shown == "clean:see you"
        })
    }

    @Test func aPauseIsCountedFromTheLastWord() {
        var patience = Patience()
        #expect(patience.judge(words: "", at: 7.9) == .goOn)
        #expect(patience.judge(words: "one", at: 8.5) == .goOn)
        #expect(patience.judge(words: "one two", at: 30) == .goOn)
        #expect(patience.judge(words: "one two", at: 59.9) == .goOn)
        #expect(patience.judge(words: "one two", at: 60) == .finish)
        var silent = Patience()
        #expect(silent.judge(words: "", at: 8) == .nothingHeard)
    }

    @Test func aTalkerIsStoppedAfterFiveMinutes() {
        var patience = Patience()
        #expect(patience.judge(words: "one", at: 299) == .goOn)
        #expect(patience.judge(words: "one two", at: 300) == .finish)
    }
}
