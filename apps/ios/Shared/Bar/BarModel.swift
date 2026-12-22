import CoreGraphics
import Foundation
import Observation

/// The state machine of the talk bar. Views and the keyboard report events, the dictation reports
/// words, and `state` says what to draw. Three rules come before everything else: words are saved
/// before the text field is touched, only text proven to be ours is deleted, and whatever ends a
/// dictation, its words end up in the field, in History or under a button.
@Observable
final class BarModel {
    struct Parts {
        var field: any HostField
        /// The dictation for a touch on Dictate: the app's live session, else one in place.
        var session: () -> any Dictating
        /// A dictation the app is already running for this keyboard.
        var running: () -> (any Dictating)? = { nil }
        /// The final text, a language model included. May take its time.
        var clean: (_ heard: String, _ mode: String) async -> String
        /// The final text by the rules alone, at once.
        var rules: (_ heard: String, _ mode: String) -> String
        var history = Dictations()
        var preferences = Preferences()
        var clock: any BarClock = SystemClock()
        var leftovers = Leftovers.shared
        var memory = KeyboardMemory()
        var microphoneNeverAsked: () -> Bool = { false }
        var open: (Destination) -> Void = { _ in }
        var feel: (BarFeel) -> Void = { _ in }
        var announce: (String) -> Void = { _ in }
    }

    enum Limit {
        static let startingMicrophone: TimeInterval = 5
        static let silence: TimeInterval = 30
        static let longest: TimeInterval = 300
        /// A microphone that delivers nothing for this long is gone.
        static let stalled: TimeInterval = 2
        static let rewriter: TimeInterval = 2
        /// More than a dictation session allows itself for its last words.
        static let result: TimeInterval = 9
        static let noticeStays: TimeInterval = 20
        static let typingPause: TimeInterval = 5
        static let cancelDistance: CGFloat = 80
        static let slideStarts: CGFloat = 20
    }

    var state = BarState.rest
    var isChoosingMode = false
    private(set) var mode: String
    /// How far “Slide to cancel” follows the finger.
    private(set) var slide: CGFloat = 0
    private(set) var secondsSpoken = 0
    /// What Insert last would insert.
    private(set) var lastText: String?
    private(set) var isTyping = false
    private(set) var hasFullAccess = true
    var suggestions: [Suggestion] = []
    /// The dictation the bar shows, or the one it can still take back.
    var take: Take?

    @ObservationIgnored let parts: Parts
    @ObservationIgnored var alarms = Alarms() { didSet { setAlarm() } }
    /// What still has to be written, while the field is slow to answer.
    @ObservationIgnored var writing: Goal?
    /// The words of an earlier dictation that never reached a field.
    @ObservationIgnored var unplaced: Take?
    @ObservationIgnored var isVoiceOverRunning = false
    @ObservationIgnored private var isPressed = false
    /// An earlier dictation still giving its last words. The next one waits for it.
    @ObservationIgnored private var leaving: Take?
    @ObservationIgnored private var progress = (seconds: 0.0, at: 0.0)
    /// Texts still at the language model.
    @ObservationIgnored var cleaning = 0

    init(_ parts: Parts) {
        self.parts = parts
        mode = parts.preferences.mode
    }

    var now: TimeInterval { parts.clock.now }
    var shownSuggestions: [Suggestion] { isTyping ? suggestions : [] }
    /// The dictation on screen, or one whose last words are still on their way.
    var isBusy: Bool { state.talk != nil || state.isFinishing || leaving != nil || cleaning > 0 }

    // MARK: Events

    func handle(_ event: BarEvent) {
        switch event {
        case .appeared(let hasFullAccess): appear(hasFullAccess)
        case .hidden: hide()
        case .talkPressed: press()
        case .talkMoved(let distance): move(distance)
        case .talkReleased: release()
        case .toggled: toggle()
        case .cancelTapped: if state.talk != nil { cancel() }
        case .keepAsSpokenTapped: if state.isFinishing { keepAsSpoken() }
        case .sideTapped: stepBack()
        case .noticeTapped: pressNoticeButton()
        case .stepsClosed: if state == .fullAccessSteps { state = .rest }
        case .modeTapped: chooseMode()
        case .modeChosen(let id):
            mode = id
            parts.preferences.mode = id
            isChoosingMode = false
        case .insertLastTapped: insertLast()
        case .typed: type()
        case .fieldChanged: lookAtField()
        case .languageDownload(let percent, let isRunning): showDownload(percent, isRunning)
        }
    }

    private func appear(_ hasFullAccess: Bool) {
        self.hasFullAccess = hasFullAccess
        mode = parts.preferences.mode
        guard hasFullAccess else { return show(.needsFullAccess) }
        if let session = parts.running() {
            parts.memory.handedOffAt = nil
            return adopt(session)
        }
        if let left = leftTake() {
            take = left
            return show(.wordsSafe(afterClosing: true))
        }
        if state.talk == nil, !state.isFinishing { state = .rest }
    }

    /// Words of this field that lost their keyboard, or that the app heard and could not deliver.
    private func leftTake() -> Take? {
        if let left = parts.leftovers.take, left.fieldID == parts.field.fieldID {
            parts.leftovers.take = nil
            return left
        }
        guard let handedOffAt = parts.memory.handedOffAt else { return nil }
        parts.memory.handedOffAt = nil
        guard let newest = parts.history.newest(), newest.origin != .keyboard, !newest.delivered,
              newest.date > handedOffAt, -newest.date.timeIntervalSinceNow < 600 else { return nil }
        return Take(found: newest, session: parts.session(), field: parts.field)
    }

    private func hide() {
        isPressed = false
        isChoosingMode = false
        isTyping = false
        writing = nil
        alarms.clear(allBut: .result)
        switch state {
        case .opening, .listening:
            leave(.hidden)
        case .finishing:
            guard let take else { break }
            if take.heard == nil {
                leave(.hidden)
            } else {
                take.ending = .hidden
                parts.leftovers.take = take
            }
        case .notice(.wordsSafe, _):
            parts.leftovers.take = take
        default: break
        }
        take = nil
        state = .rest
    }

    // MARK: Dictate, Stop and Cancel

    private func press() {
        switch state {
        case .opening, .listening: stop()
        case .finishing, .fullAccessSteps: break
        case .rest, .inserted, .undoable, .cancelled, .notice:
            start()
            guard state.talk != nil else { return }
            isPressed = true
            alarms[.hold] = now + Tokens.Seconds.holdThreshold
        }
    }

    private func toggle() {
        switch state {
        case .rest, .inserted, .undoable, .cancelled: start()
        case .listening: stop()
        default: break
        }
    }

    private func move(_ distance: CGFloat) {
        guard isPressed, let talk = state.talk, talk.isHeld else { return }
        if distance >= Limit.cancelDistance {
            isPressed = false
            slide = 0
            parts.feel(.atCancelPoint)
            return cancel()
        }
        let next = max(0, distance - Limit.slideStarts) * 0.6
        if next != slide { slide = next }
    }

    private func release() {
        guard isPressed else { return }
        isPressed = false
        alarms.clear(.hold)
        slide = 0
        if state.talk?.isHeld == true { stop() }
    }

    private func hold() {
        guard isPressed, var talk = state.talk else { return }
        talk.isHeld = true
        take?.wasHeld = true
        setTalk(talk)
    }

    func setTalk(_ talk: Talk) {
        switch state {
        case .opening(_, let isSlow): state = .opening(talk, isSlow: isSlow)
        case .listening: state = .listening(talk)
        default: break
        }
    }

    func start() {
        guard hasFullAccess else { return show(.needsFullAccess) }
        prepare()
        if leaving == nil, let session = parts.running() { return adopt(session) }
        let take = newTake(parts.session())
        state = .opening(Talk(wordsInBar: !take.live.writesLive))
        alarms[.slowStart] = now + Tokens.Seconds.slowStart
        // The dictation before this one still holds the microphone.
        if leaving == nil { begin(take) }
    }

    private func prepare() {
        if case .notice(.wordsSafe, _) = state { unplaced = take }
        isChoosingMode = false
        isTyping = false
        writing = nil
        slide = 0
        secondsSpoken = 0
        alarms.clear(allBut: .result)
    }

    private func newTake(_ session: any Dictating) -> Take {
        let take = Take(
            session: session, field: parts.field, allowsLive: parts.preferences.liveWordsInField,
            history: parts.preferences.saveHistory ? parts.history : nil)
        self.take = take
        return take
    }

    private func begin(_ take: Take) {
        alarms[.giveUpStarting] = now + Limit.startingMicrophone
        connect(take)
        take.session.start(mode: mode)
        watch(take)
    }

    /// Shows a dictation that runs already, with the words it has.
    private func adopt(_ session: any Dictating) {
        prepare()
        let take = newTake(session)
        state = .opening(Talk(wordsInBar: !take.live.writesLive))
        alarms[.giveUpStarting] = now + Limit.startingMicrophone
        connect(take)
        watch(take)
        if !session.words.text.isEmpty { hear(session.words.text, take) }
    }

    // The session keeps the bar alive until the last words are saved, even when the keyboard is gone.
    private func connect(_ take: Take) {
        take.session.onWords = { self.hear($0, take) }
        take.session.onFinish = { self.finish($0, take) }
    }

    /// Follows the microphone from opening to open.
    private func watch(_ take: Take) {
        guard take === self.take, case .opening = state else { return }
        let phase = withObservationTracking { take.session.phase } onChange: { [weak self] in
            Task { @MainActor in self?.watch(take) }
        }
        if phase == .listening { hearSound(take) }
    }

    private func hearSound(_ take: Take) {
        guard take === self.take, case .opening(let talk, _) = state else { return }
        state = .listening(talk)
        progress = (take.session.seconds, now)
        alarms.clear(.slowStart, .giveUpStarting)
        alarms[.noWords] = now + Tokens.Seconds.noSpeech
        alarms[.longest] = now + Limit.longest
        alarms[.pulse] = now + 0.25
        parts.feel(.listening)
    }

    func stop() {
        guard let take, state.talk != nil else { return }
        guard leaving == nil else {
            self.take = nil
            alarms.clear(allBut: .result)
            state = .rest
            return
        }
        close(take, .stopped)
        parts.feel(.stopped)
    }

    /// The microphone closes, and the last words are on their way.
    func close(_ take: Take, _ ending: Take.Ending) {
        take.ending = ending
        isPressed = false
        isChoosingMode = false
        slide = 0
        state = .finishing()
        alarms.clear(allBut: .write)
        if mode != "raw", ending == .stopped {
            alarms[.rewriting] = now + 0.15
        }
        alarms[.result] = now + Limit.result
        take.session.stop()
    }

    /// The dictation ends out of sight: the user went on to something else.
    private func leave(_ ending: Take.Ending) {
        guard let take else { return }
        isPressed = false
        writing = nil
        self.take = nil
        state = .rest
        guard leaving == nil else { return }
        take.ending = ending
        if !take.words.isEmpty {
            // iOS may stop this process before the last words come.
            take.text = wordsByRules(take.words)
            take.save(text: take.text ?? take.words, mode: mode)
            if ending == .hidden { parts.leftovers.take = take }
        }
        leaving = take
        alarms.clear(allBut: .typing)
        alarms[.result] = now + Limit.result
        take.session.stop()
    }

    private func cancel() {
        guard let take else { return }
        isPressed = false
        isChoosingMode = false
        slide = 0
        alarms.clear(allBut: .result)
        guard leaving == nil else {
            self.take = nil
            state = .rest
            return
        }
        disconnect(take)
        take.hear(take.session.cancel())
        guard !take.words.isEmpty else {
            self.take = nil
            state = .rest
            return
        }
        take.heard = take.words
        take.save(text: wordsByRules(take.words), mode: mode)
        unplaced = take
        state = .cancelled()
        alarms[.confirmation] = now + Tokens.Seconds.confirmation
        alarms[.stepBack] = now + stepBackTime
        parts.feel(.cancelled)
        parts.announce(BarCopy.cancelled)
        write(.remove)
    }

    private func disconnect(_ take: Take) {
        take.session.onWords = nil
        take.session.onFinish = nil
    }

    // MARK: Words

    private func hear(_ text: String, _ take: Take) {
        guard take === self.take, take.heard == nil else {
            // Out of sight. The words count, the field is no longer ours.
            return take.hear(text)
        }
        if case .opening = state { hearSound(take) }
        take.hear(text)
        guard !take.words.isEmpty else { return }
        if state.isListening {
            alarms.clear(.noWords)
            alarms[.silence] = now + Limit.silence
        }
        take.saveDraft(mode: mode, at: now)
        guard state.talk?.wordsInBar != true, take.ending == nil || take.ending == .stopped,
              take.live.writesLive else { return }
        write(.live)
    }

    /// The dictation is over, whoever ended it.
    private func finish(_ result: DictationResult, _ take: Take) {
        guard take.heard == nil else { return }
        disconnect(take)
        take.hear(result.heard)
        alarms.clear(.result)
        let isLeaving = take === leaving
        if isLeaving { leaving = nil }
        defer { if isLeaving { beginWaiting() } }

        if take === self.take, state.talk != nil {
            // It ended by itself: a call, or a microphone that broke.
            take.ending = .stopped
            take.wasInterrupted = result.problem != nil && !take.words.isEmpty
            isPressed = false
            isChoosingMode = false
            slide = 0
            state = .finishing()
            alarms.clear(allBut: .write)
        }
        guard !take.words.isEmpty else { return endWithoutWords(take, result.problem) }
        take.heard = take.words
        clean(take)
    }

    private func beginWaiting() {
        guard let take, case .opening = state else { return }
        begin(take)
    }

    private func endWithoutWords(_ take: Take, _ problem: ListeningProblem?) {
        take.session.dismiss()
        guard take === self.take else { return }
        self.take = nil
        let seconds = take.session.seconds
        if let problem {
            show(Notice(problem, heardSound: seconds > 0, neverAsked: parts.microphoneNeverAsked()))
        } else if take.ending == .stopped, take.wasHeld || seconds > 2 {
            show(.nothingHeard)
        } else {
            state = .rest
        }
    }

    // MARK: Modes and earlier words

    private func chooseMode() {
        if state.isFinishing || state == .fullAccessSteps { return }
        isChoosingMode.toggle()
        guard isChoosingMode else { return }
        isTyping = false
        lastText = state.talk == nil ? unplaced?.text ?? newestText : nil
    }

    private var newestText: String? {
        guard hasFullAccess, parts.preferences.saveHistory else { return nil }
        return parts.history.newest()?.text
    }

    private func insertLast() {
        guard state.talk == nil, !state.isFinishing, let lastText else { return }
        isChoosingMode = false
        endStepBack()
        var live = LiveField(field: parts.field, allowsLive: true)
        _ = live.write(lastText, to: parts.field, at: now)
        if let unplaced, unplaced.text == lastText {
            unplaced.markDelivered()
            self.unplaced = nil
        }
        parts.feel(.inserted)
    }

    // MARK: Keys and the field

    private func type() {
        isTyping = true
        alarms[.typing] = now + Limit.typingPause
        switch state {
        case .opening, .listening:
            leave(.typedOver)
        case .finishing:
            if let take, take.heard != nil { typeOverCleaning(take) } else { leave(.typedOver) }
        case .inserted, .undoable, .cancelled, .notice:
            endStepBack()
        case .rest, .fullAccessSteps: break
        }
        writing = nil
        alarms.clear(.write)
    }

    /// Nothing can be taken back any more.
    func endStepBack() {
        writing = nil
        alarms.clear(.confirmation, .stepBack, .notice, .appOpens, .moved, .write)
        if case .notice(.wordsSafe, _) = state { unplaced = take }
        take = nil
        state = .rest
    }

    // MARK: Time

    private func setAlarm() {
        parts.clock.wake(at: alarms.next) { [weak self] in self?.ring() }
    }

    private func ring() {
        while let alarm = alarms.ring(at: now) { ring(alarm) }
    }

    private func ring(_ alarm: Alarms.Kind) {
        switch alarm {
        case .hold: hold()
        case .slowStart: if case .opening(let talk, _) = state { state = .opening(talk, isSlow: true) }
        case .giveUpStarting: giveUpStarting()
        case .noWords, .silence, .longest: stop()
        case .pulse: checkMicrophone()
        case .rewriting: if state.isFinishing { state = .finishing(isSlow: true) }
        case .rewriterBudget: if let take, take.text != nil { place(take) }
        case .result: giveUpWaiting()
        case .write: if let writing { write(writing) }
        case .confirmation: confirmed()
        case .stepBack, .notice: endStepBack()
        case .appOpens: if case .notice(let notice, _) = state { state = .notice(notice, didNotOpen: true) }
        case .emptied: endIfSent()
        case .moved: if let take, !take.isShown(in: parts.field) { endStepBack() }
        case .typing: isTyping = false
        }
    }

    private func giveUpStarting() {
        guard let take, case .opening = state else { return }
        disconnect(take)
        take.hear(take.session.cancel())
        self.take = nil
        show(.cannotRecord)
    }

    private func giveUpWaiting() {
        guard let take = leaving ?? take else { return }
        disconnect(take)
        take.hear(take.session.cancel())
        finish(DictationResult(heard: "", text: "", mode: mode, seconds: take.session.seconds), take)
    }

    private func checkMicrophone() {
        guard let take, state.isListening else { return }
        let seconds = take.session.seconds
        if seconds != progress.seconds { progress = (seconds, now) }
        if now - progress.at >= Limit.stalled { return stop() }
        if Int(seconds) != secondsSpoken { secondsSpoken = Int(seconds) }
        alarms[.pulse] = now + 0.25
    }

    private func confirmed() {
        switch state {
        case .inserted: state = .undoable
        case .cancelled: state = .cancelled(showsMode: true)
        default: break
        }
    }

    var stepBackTime: TimeInterval { isVoiceOverRunning ? 20 : Tokens.Seconds.undo }
}
