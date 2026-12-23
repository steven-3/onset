import Foundation
import Testing
@testable import Onset

/// Words for a password, a one-time code or a card number, when the keyboard cannot listen and the
/// person opens Onset to do it. They get into their field, and nowhere else.
@MainActor @Suite(.serialized)
struct PrivateHandoffTests {
    let world = LinkWorld()
    let number = "4111 1111 1111 1111"

    /// The keyboard as it is in another app, with a real link to Onset.
    private final class Host {
        let field = HostTextField()
        let voice = SpokenDictation()
        let app: RemoteSession
        var opened: [URL] = []
        private(set) var bar: BarModel!

        init(_ world: LinkWorld, isPrivate: Bool) {
            app = world.keyboard()
            (field.isPrivate, field.takesLiveWords, world.isFieldPrivate) = (isPrivate, !isPrivate, isPrivate)
            let preferences = Preferences(UserDefaults(suiteName: "onset-test-\(UUID().uuidString)")!)
            (preferences.mode, preferences.saveHistory) = ("raw", world.savesHistory)
            bar = BarModel(.init(
                field: field, inPlace: { [voice] in voice }, app: app, isAppReady: { [app] in app.isAvailable },
                clean: { heard, _ in heard }, rules: { heard, _ in heard }, history: world.history,
                drafts: Drafts(folder: world.folder), unclaimed: { [app] in app.unclaimed },
                preferences: preferences, leftovers: Leftovers(), open: { [weak self] in $0.url.map { self?.opened.append($0) } }))
        }
        func appear() {
            app.look()
            bar.handle(.appeared(hasFullAccess: true))
        }
    }

    private func speak(_ words: String, to app: Listener) async {
        app.start(.privateHandoff, mode: "raw")
        await world.says(words, in: app)
    }

    // MARK: The way there and back

    @Test(arguments: [true, false]) func theKeyboardSaysWhatKindOfFieldItIs(_ isPrivate: Bool) throws {
        let host = Host(world, isPrivate: isPrivate)
        host.appear()
        host.bar.handle(.talkPressed)
        host.voice.finish("", problem: .needsApp)
        host.bar.handle(.noticeTapped)
        #expect(try OutsideLink(#require(host.opened.first)) == .listen(mode: nil, isPrivate: isPrivate))
    }

    enum Return: CaseIterable { case whileItListens, afterStop, afterOnsetWasEnded }

    @Test(arguments: Return.allCases, [true, false])
    func theWordsGetIntoTheirFieldAndNowhereElse(_ moment: Return, savesHistory: Bool) async {
        (world.savesHistory, world.stay) = (savesHistory, nil)
        await speak(number, to: world.launchApp())
        #expect(world.files(with: "4111 1111").isEmpty, "no keyboard shows them yet")
        if moment != .whileItListens {
            await world.app?.finish()
            #expect(world.files(with: "4111 1111") == ["app.json"], "for the keyboard")
        }
        if moment == .afterOnsetWasEnded { world.killApp() }

        let host = Host(world, isPrivate: true)
        host.appear()
        if moment == .whileItListens {
            await until("the bar shows them") { host.app.words.text == number }
            #expect(host.bar.state.talk?.wordsInBar == true)
            host.bar.handle(.toggled)
        }
        await until("in the field") { host.field.text.hasSuffix(number) }
        await until("gone from every file", within: 5) { world.files(with: "4111 1111").isEmpty }
        await until("Onset has nothing left") { world.app.map { $0.outcome == nil && $0.isOver } ?? true }
        #expect(world.clipboard == nil)

        world.killApp()
        let next = world.launchApp()
        await next.rescue?.value
        #expect(world.files(with: "4111 1111").isEmpty && next.rescued.isEmpty && world.history.all().isEmpty)
    }

    /// iOS names the kind of the field a moment after the keyboard is there.
    @Test func aFieldThatTurnsOutToBePrivateGetsThemThen() async {
        let app = world.launchApp()
        await speak(number, to: app)
        await app.finish()
        let host = Host(world, isPrivate: false)
        host.appear()
        try? await Task.sleep(for: .milliseconds(150))
        #expect(host.field.text.isEmpty)
        (host.field.isPrivate, world.isFieldPrivate) = (true, true)
        host.appear()
        await until("in the field") { host.field.text.hasSuffix(number) }
    }

    @Test(arguments: [true, false]) func anotherFieldNeverGetsThem(savesHistory: Bool) async {
        world.savesHistory = savesHistory
        let app = world.launchApp()
        await speak(number, to: app)
        let chat = Host(world, isPrivate: false)
        chat.appear()
        #expect(!chat.app.isActive && chat.bar.state == .rest)
        await app.finish()
        chat.appear()
        chat.bar.handle(.modeTapped)
        try? await Task.sleep(for: .milliseconds(150))
        #expect(chat.field.text.isEmpty && chat.bar.lastText == nil && chat.app.unclaimed == nil)
        #expect(world.files(with: "4111 1111") == ["app.json"], "they still wait for their own field")
    }

    /// The same keyboard was over the private field first.
    @Test func aKeyboardThatMovedOnLetsGoOfThem() async {
        let app = world.launchApp()
        world.isFieldPrivate = true
        let keyboard = world.keyboard()
        await speak("four one", to: app)
        await until("followed") {
            keyboard.look()
            return keyboard.isActive
        }
        world.isFieldPrivate = false
        await until("let go") { !keyboard.isActive }
        await app.finish()
        var got: [String] = []
        keyboard.onFinish = { got.append($0.heard) }
        keyboard.look()
        try? await Task.sleep(for: .milliseconds(100))
        #expect(got.isEmpty)
        world.isFieldPrivate = true
        keyboard.look()
        await until("back") { got == ["four one"] }
    }

    // MARK: Nobody comes back

    @Test(arguments: [true, false]) func wordsNobodyCameForAreGone(savesHistory: Bool) async {
        (world.savesHistory, world.stay, world.timing.resultFresh) = (savesHistory, nil, 0.3)
        let app = world.launchApp()
        await speak(number, to: app)
        await app.finish()
        #expect(!app.isOver && world.awake == 1, "iOS leaves Onset running until they are gone")
        await until("gone", within: 3) { world.files(with: "4111 1111").isEmpty }
        #expect(app.outcome == nil && app.isOver && world.awake == 0)
        world.killApp()
        let next = world.launchApp()
        await next.rescue?.value
        #expect(world.files(with: "4111 1111").isEmpty && next.rescued.isEmpty && world.history.all().isEmpty)
    }

    @Test func theyAreGoneBeforeIOSStopsTheApp() async {
        world.stay = nil
        let app = world.launchApp()
        await speak(number, to: app)
        await app.finish()
        #expect(world.files(with: "4111 1111") == ["app.json"])
        world.timeIsUp()
        #expect(world.files(with: "4111 1111").isEmpty && app.outcome == nil && world.awake == 0)
    }

    @Test(arguments: [true, false], [true, false])
    func theyEndWithTheAppThatHeardThem(isFinished: Bool, savesHistory: Bool) async {
        world.savesHistory = savesHistory
        await speak(number, to: world.launchApp())
        if isFinished { await world.app?.finish() }
        try? await Task.sleep(for: .milliseconds(60))
        world.killApp()
        let next = world.launchApp()
        await next.rescue?.value
        #expect(world.files(with: "4111 1111").isEmpty && next.rescued.isEmpty && world.history.all().isEmpty)
        let keyboard = Host(world, isPrivate: true)
        keyboard.appear()
        try? await Task.sleep(for: .milliseconds(100))
        #expect(keyboard.field.text.isEmpty)
    }

    @Test func cancelledOnesAreGoneAtOnce() async {
        let app = world.launchApp()
        await speak(number, to: app)
        app.cancel()
        #expect(world.files(with: "4111 1111").isEmpty && app.isOver && world.history.all().isEmpty)
    }

    // MARK: Private words share no dictation with others

    @Test(arguments: [DictationPurpose.app, .handoff, .shortcut], [true, false])
    func aDictationThatRunsEndsFirstAndKeepsItsWords(_ purpose: DictationPurpose, savesHistory: Bool) async {
        world.savesHistory = savesHistory
        let app = world.launchApp()
        app.start(purpose, mode: "casual")
        await world.says("see you at eight", in: app)
        app.start(.privateHandoff, mode: "raw")
        #expect(!app.isOver)
        await until("the private one listens") { app.purpose == .privateHandoff }
        await world.says(number, in: app)
        await app.finish()
        #expect(world.history.all().map(\.heard) == (savesHistory ? ["see you at eight"] : []))
        #expect(world.clipboard == (purpose == .handoff ? nil : "casual:see you at eight"))
        // The keyboard cannot get them any more, so Onset shows them.
        #expect(app.rescued.map(\.result.text) == (purpose == .handoff && !savesHistory ? ["casual:see you at eight"] : []))
        #expect(world.files(with: "4111 1111") == ["app.json"] && world.glance.wordUpdates.allSatisfy { !$0.contains("4111") })
    }

    @Test func anOrdinaryDictationAfterAPrivateOneHasNoneOfItsWords() async {
        let app = world.launchApp()
        await speak(number, to: app)
        app.start(.handoff, mode: "casual")
        await until("the next one listens") { app.purpose == .handoff }
        #expect(world.files(with: "4111 1111").isEmpty)
        await world.says("see you", in: app)
        await app.finish()
        #expect(world.history.all().map(\.heard) == ["see you"])
    }

    // MARK: What the keyboard took, whatever the field

    /// iOS has Onset stopped when the keyboard takes the words, and ends it before it runs again.
    @Test func wordsTheKeyboardTookFromAnAppThatWasEndedLeaveItsHistory() async {
        world.stay = nil
        world.launchApp().start(.handoff, mode: "raw")
        await world.says("see you at eight", in: world.app!)
        await world.app?.finish()
        #expect(world.history.all().count == 1)
        world.killApp()
        let host = Host(world, isPrivate: true)
        host.appear()
        await until("in the field") { host.field.text.hasSuffix("see you at eight") }
        let next = world.launchApp()
        await next.rescue?.value
        #expect(world.history.all().isEmpty && world.files(with: "see you at eight").isEmpty)
    }

    /// Onset goes on where iOS stopped it, and never got the signal.
    @Test func anAppThatWasStoppedForgetsThemWhenItIsBack() async {
        world.stay = nil
        let app = world.launchApp()
        app.start(.handoff, mode: "casual")
        await world.says("see you at eight", in: app)
        await app.finish()
        world.signals.delivery = .never
        let host = Host(world, isPrivate: true)
        host.appear()
        await until("in the field") { !host.field.text.isEmpty }
        await until("the keyboard clears the shared file") { !world.written.contains("see you at eight") }
        #expect(world.history.all().count == 1)
        app.look()
        #expect(world.history.all().isEmpty && app.isOver)
    }
}
