import AVFAudio
import UIKit

/// The microphone, the recognizer and the text rules, made when they are needed and let go when
/// the keyboard is hidden.
final class KeyboardSpeech {
    let app: RemoteSession
    private let preferences = Preferences()
    private let page: KeptMicrophone
    private let shelf = KeptMicrophone.Shelf.shared
    /// The iPhone's own microphone is wanted. Not with a wired headset: that costs nothing to use.
    private var prefersOwn = true

    private lazy var cleaner = Cleaner(
        rewriter: AppleRewriter(isWanted: { [preferences] in preferences.rewritesWithApple }))
    /// At once, for words that have to be safe before anything else happens to them.
    private lazy var rules = Cleaner(rewriter: nil)

    init(hasFullAccess: @escaping () -> Bool, isFieldPrivate: @escaping () -> Bool) {
        page = KeptMicrophone(hasFullAccess: hasFullAccess)
        app = RemoteSession(.init(isFieldPrivate: isFieldPrivate))
    }

    /// The bar cleans the words itself: the mode may change while the user talks, and the spoken
    /// words have to be saved before anything else happens to them.
    private(set) lazy var inPlace = DictationSession(.init(
        source: { [unowned self] in
            let microphone = page.open()
            microphone.prefersOwn = prefersOwn
            return SpeechParts.microphone(microphone)
        },
        recognizer: { SpeechParts.recognizer() },
        language: { [preferences] in preferences.language },
        hints: { [unowned self] in rules.hints },
        clean: { heard, _ in heard },
        ownVoice: { [preferences] in SpeechParts.ownVoice(preferences) },
        onSound: { [weak self] in
            guard let self else { return }
            // A language model that loads would hold up the microphone.
            cleaner.prepare(mode: preferences.mode)
        }))

    /// The keyboard is about to appear. Loads the page that will listen, for whoever taps Dictate
    /// right away. The microphone stays closed.
    func preparePage(in host: UIView) {
        Task {
            // The first web view of a process holds up the main thread, for 0.1 s on a Mac. The keys are
            // drawn before that.
            try? await Task.sleep(for: .milliseconds(30))
            await page.prepare(in: host)
        }
    }

    /// The keyboard is on screen: all that a dictation needs.
    func prepare(in host: UIView) {
        Task { await page.prepare(in: host) }
        Task { [preferences] in await AppleRecognizer.prepare(language: preferences.language) }
        Task { prefersOwn = await !Self.hasWiredHeadset() }
    }

    /// The keyboard is gone. Its page waits for the next one.
    func release() { page.putAway() }

    func runLow() { page.runLow() }

    func clean(_ heard: String, mode: String) async -> String { await cleaner.clean(heard, mode: mode) }
    func cleanByRules(_ heard: String, mode: String) -> String { rules.cleanByRules(heard, mode: mode) }

    /// Off the main thread: iOS may take its time to answer while the app underneath plays.
    @concurrent private nonisolated static func hasWiredHeadset() async -> Bool {
        AVAudioSession.sharedInstance().currentRoute.outputs.contains {
            [.headphones, .usbAudio].contains($0.portType)
        }
    }

    /// Writes down how a dictation began, for "Dictation starts" in the app.
    func note(_ start: BarModel.Start) {
        var note = StartNote(total: start.total)
        (note.way, note.end) = (start.isApp ? .app : .keyboard, start.end)
        (note.waited, note.warnings) = (start.waited, shelf.warnings)
        shelf.warnings = 0
        // Without a microphone asked for, `opening` is from the dictation before.
        if !start.isApp, start.waited < start.total, let microphone = page.microphone {
            func afterTap(_ time: Duration?) -> Double? { time.map { start.waited + $0 / .seconds(1) } }
            let opening = microphone.opening
            (note.page, note.pageReady) = (opening.page, afterTap(opening.pageReady))
            (note.microphone, note.outlet) = (afterTap(opening.microphone), afterTap(opening.outlet))
            note.isOwnMicrophone = opening.isOwn
            note.recognizer = afterTap(inPlace.recognizerReady)
            note.endings = microphone.endings
            note.gaveBack = microphone.closing.map { $0 / .seconds(1) }
            microphone.endings = 0
        }
        let notes = StartNotes(folder: .shared)
        // Later, and not here: the first words are on their way.
        Task.detached(priority: .utility) { notes.add(note) }
    }
}
