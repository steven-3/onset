import Foundation
import Testing
@testable import Onset

/// Signals between two ends in one process, as badly behaved as a test wants them.
final class TestSignals: Signals {
    enum Delivery: CaseIterable { case atOnce, late, twice, never }
    var delivery = Delivery.atOnce

    private final class Ear {
        let heard: @MainActor () -> Void
        init(_ heard: @escaping @MainActor () -> Void) { self.heard = heard }
    }
    private struct WeakEar { weak var ear: Ear? }
    private var ears: [Signal: [WeakEar]] = [:]

    func listen(for signal: Signal, _ heard: @escaping @MainActor () -> Void) -> AnyObject {
        let ear = Ear(heard)
        ears[signal, default: []].append(WeakEar(ear: ear))
        return ear
    }

    func post(_ signal: Signal) {
        let all = (ears[signal] ?? []).compactMap(\.ear)
        let ring = { all.forEach { $0.heard() } }
        switch delivery {
        case .atOnce: Task { ring() }
        case .late: Task { try? await Task.sleep(for: .milliseconds(60)); ring() }
        case .twice: Task { ring(); ring(); try? await Task.sleep(for: .milliseconds(80)); ring() }
        case .never: break
        }
    }
}

final class FakeGlance: GlanceDisplay {
    var isAllowed = true
    private(set) var stages: [Glance.Stage] = []
    private(set) var wordUpdates: [String] = []
    private(set) var isShowing = false
    var onShow: () -> Void = {}
    var whileUpdating: () async -> Void = {}

    func show(_ glance: Glance) throws {
        onShow()
        isShowing = true
        stages.append(glance.stage)
    }
    func update(_ glance: Glance, announces: Bool) async {
        await whileUpdating()
        if stages.last != glance.stage { stages.append(glance.stage) }
        if !glance.words.isEmpty, wordUpdates.last != glance.words { wordUpdates.append(glance.words) }
    }
    func remove() async { isShowing = false }
}

/// The app and the keyboard, with a folder of their own.
final class LinkWorld {
    let root = FileManager.default.temporaryDirectory.appending(path: "onset-link-\(UUID().uuidString)")
    let signals = TestSignals()
    let microphone = FakeMicrophone()
    let recognizer = FakeRecognizer()
    let glance = FakeGlance()
    var clipboard: String?
    var clipboardWorks = true
    var savesHistory = true
    var stay: Duration? = .seconds(30)
    var limits = Listener.Limits(
        noWord: 20, noWordInHandoff: 20, silence: 20, opening: 5, done: .milliseconds(120), tail: .milliseconds(50))
    var timing = LinkTiming(
        beat: 0.02, restingBeat: 0.04, deadAfter: 0.7, keyboardGoneAfter: 0.8,
        answerWithin: 0.7, finishWithin: 0.8, resultFresh: 30)
    /// How often iOS was asked for time to finish and not told that it is over.
    private(set) var awake = 0
    private(set) var wasAwakeWhileCleaning: Bool?
    /// What iOS calls before it stops the app.
    private(set) var timeIsUp: () -> Void = {}
    /// The keyboard is over a password, a one-time code or a card number.
    var isFieldPrivate = false
    var app: Listener?

    var folder: LinkFolder { LinkFolder(url: root.appending(path: "Link")) }
    var history: Dictations { Dictations(folder: root.appending(path: "History")) }

    isolated deinit { try? FileManager.default.removeItem(at: root) }

    func parts() -> Listener.Parts {
        Listener.Parts(
            speech: .init(
                source: { [microphone] in microphone }, recognizer: { [recognizer] in recognizer },
                clean: { [weak self] heard, mode in
                    self.map { $0.wasAwakeWhileCleaning = $0.awake > 0 }
                    return heard == "um" ? "" : "\(mode):\(heard)"
                },
                finishBudget: .milliseconds(200), silenceBudget: 0.5, longest: 60, tail: .milliseconds(20)),
            folder: folder, signals: signals, timing: timing, limits: limits, history: history,
            savesHistory: { [weak self] in self?.savesHistory ?? false },
            stayReady: { [weak self] in self?.stay },
            copy: { [weak self] text in
                guard let self, clipboardWorks else { return false }
                clipboard = text
                return true
            },
            glance: glance,
            stayAwake: { [weak self] timeIsUp in
                self?.awake += 1
                self?.timeIsUp = timeIsUp
                return { [weak self] in self?.awake -= 1 }
            })
    }

    @discardableResult func launchApp() -> Listener {
        let listener = Listener(parts())
        app = listener
        return listener
    }

    /// As iOS does it: nothing is tidied up.
    func killApp() { app = nil }

    func keyboard() -> RemoteSession {
        RemoteSession(.init(
            folder: folder, signals: signals, timing: timing,
            isFieldPrivate: { [weak self] in self?.isFieldPrivate == true }))
    }

    /// Everything the two processes left in their shared folder.
    var written: String {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder.url, includingPropertiesForKeys: nil)) ?? []
        return files.compactMap { try? String(contentsOf: $0, encoding: .utf8) }.joined()
    }

    /// The files that have `words` in them: the shared folder, History, and whatever else is there.
    func files(with words: String) -> [String] {
        let all = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
        return all.filter { (try? String(contentsOf: $0, encoding: .utf8))?.contains(words) == true }.map(\.lastPathComponent)
    }

    /// Talks until the dictation listens and shows the words.
    func says(_ words: String, in dictation: any Dictating) async {
        await until("listening") {
            if microphone.isOpen { microphone.say() }
            return dictation.phase == .listening
        }
        recognizer.hears(words)
        recognizer.final = words
        await until("“\(words)” shows") { dictation.words.text == words }
    }
}

func until(
    _ what: String, within seconds: Double = 15, sourceLocation: SourceLocation = #_sourceLocation,
    _ condition: () -> Bool
) async {
    let end = Date(timeIntervalSinceNow: seconds)
    while !condition(), Date() < end { try? await Task.sleep(for: .milliseconds(5)) }
    #expect(condition(), "\(what)", sourceLocation: sourceLocation)
}
