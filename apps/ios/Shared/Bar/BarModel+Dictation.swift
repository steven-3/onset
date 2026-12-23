import CoreGraphics
import Foundation
import Observation

/// One dictation, from the first touch to its last word.
extension BarModel {
    // MARK: Dictate, Stop and Cancel

    func press() {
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

    func toggle() {
        switch state {
        case .rest, .inserted, .undoable, .cancelled: start()
        case .listening: stop()
        default: break
        }
    }

    func move(_ distance: CGFloat) {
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

    func release() {
        guard isPressed else { return }
        isPressed = false
        alarms.clear(.hold)
        slide = 0
        if state.talk?.isHeld == true { stop() }
    }

    func hold() {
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
        if leaving == nil, let app = parts.app, app.isActive { return adopt(app) }
        // The app writes down what it hears, and does not know that a field is private.
        let app = !parts.field.isPrivate && parts.isAppReady() ? parts.app : nil
        let take = newTake(app ?? parts.inPlace())
        state = .opening(Talk(wordsInBar: !take.live.writesLive))
        tap = (now, nil, false)
        alarms[.slowStart] = now + Tokens.Seconds.slowStart
        // The dictation before this one still holds the microphone.
        if leaving == nil { begin(take) }
    }

    func prepare() {
        keepUnplaced()
        isChoosingMode = false
        isTyping = false
        writing = nil
        slide = 0
        secondsSpoken = 0
        alarms.clear(allBut: .result)
    }

    func newTake(_ session: any Dictating) -> Take {
        let take = makeTake(session)
        self.take = take
        return take
    }

    func makeTake(_ session: any Dictating) -> Take {
        Take(
            session: session, field: parts.field, allowsLive: parts.preferences.liveWordsInField,
            history: parts.preferences.saveHistory ? parts.history : nil,
            drafts: parts.preferences.saveHistory ? nil : parts.drafts)
    }

    func begin(_ take: Take) {
        alarms[.giveUpStarting] = now + Limit.startingMicrophone
        if let tap { self.tap = (tap.at, now, take.session === parts.app) }
        connect(take)
        take.session.start(mode: mode)
        watch(take)
    }

    func noteStart(_ end: StartNote.End) {
        guard let tap else { return }
        self.tap = nil
        parts.started(Start(total: now - tap.at, waited: (tap.asked ?? now) - tap.at, end: end, isApp: tap.isApp))
    }

    /// Shows a dictation that runs already, with the words it has.
    func adopt(_ session: any Dictating) {
        prepare()
        let take = newTake(session)
        state = .opening(Talk(wordsInBar: !take.live.writesLive))
        alarms[.giveUpStarting] = now + Limit.startingMicrophone
        connect(take)
        watch(take)
        if !session.words.text.isEmpty { hear(session.words.text, take) }
    }

    // The session keeps the bar alive until the last words are saved, even when the keyboard is gone.
    func connect(_ take: Take) {
        take.session.onWords = { self.hear($0, take) }
        take.session.onFinish = { self.finish($0, take) }
    }

    /// Follows the microphone from opening to open.
    func watch(_ take: Take) {
        guard take === self.take, case .opening = state else { return }
        let phase = withObservationTracking { take.session.phase } onChange: { [weak self] in
            Task { @MainActor in self?.watch(take) }
        }
        if phase == .listening { hearSound(take) }
    }

    func hearSound(_ take: Take) {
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
        alarms.clear(allBut: .write, .draft)
        if mode != "raw", ending == .stopped {
            alarms[.rewriting] = now + 0.15
        }
        alarms[.result] = now + Limit.result
        take.session.stop()
    }

    /// The dictation ends out of sight: the user went on to something else.
    func leave(_ ending: Take.Ending) {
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

    func cancel() {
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
        take.text = wordsByRules(take.words)
        take.save(text: take.text ?? take.words, mode: mode)
        unplaced = take
        state = .cancelled()
        alarms[.confirmation] = now + Tokens.Seconds.confirmation
        alarms[.stepBack] = now + stepBackTime
        parts.practiced(.cancel)
        parts.feel(.cancelled)
        parts.announce(BarCopy.cancelled)
        write(.remove)
    }

    func disconnect(_ take: Take) {
        take.session.onWords = nil
        take.session.onFinish = nil
    }

    func receive(_ result: DictationResult, from app: any Dictating) {
        guard !result.heard.isEmpty else { return }
        guard state.talk == nil, !state.isFinishing else {
            // The user has begun another one.
            let take = makeTake(app)
            take.ending = .typedOver
            return finish(result, take)
        }
        prepare()
        finish(result, newTake(app))
    }

    // MARK: Words

    func hear(_ text: String, _ take: Take) {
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
        saveDraft(take)
        guard take.ending == nil || take.ending == .stopped, state.talk?.wordsInBar != true else { return }
        write(.live)
    }

    func saveDraft(_ take: Take) { alarms[.draft] = take.saveDraft(mode: mode, at: now) }

    /// The dictation is over, whoever ended it.
    func finish(_ result: DictationResult, _ take: Take) {
        guard take.heard == nil else { return }
        disconnect(take)
        take.hear(result.heard)
        alarms.clear(.result)
        let isLeaving = take === leaving
        if isLeaving { leaving = nil }
        defer { if isLeaving { beginWaiting() } }

        let talk = take === self.take ? state.talk : nil
        if let talk, take.words.isEmpty, take.session === parts.app, result.problem == .needsApp {
            // It looked ready and is not. The keyboard can still listen itself, under the same finger.
            alarms.clear(allBut: .hold)
            state = .opening(talk)
            let next = newTake(parts.inPlace())
            next.wasHeld = take.wasHeld
            return begin(next)
        }
        if talk != nil {
            // It ended by itself: a call, or a microphone that broke.
            take.ending = .stopped
            take.wasInterrupted = result.problem != nil && !take.words.isEmpty
            if case .opening = state { noteStart(.failed) }
            isPressed = false
            isChoosingMode = false
            slide = 0
            state = .finishing()
            alarms.clear(allBut: .write)
        }
        guard !take.words.isEmpty else {
            return endWithoutWords(take, result.problem)
        }
        take.heard = take.words
        // The app has written the text already, for the mode it was asked for.
        guard take.session === parts.app, !result.text.isEmpty, result.mode == mode, take.ending != .kept
        else { return clean(take) }
        take.text = result.text
        take.save(text: result.text, mode: mode)
        place(take)
    }

    func beginWaiting() {
        guard let take, case .opening = state else { return }
        begin(take)
    }

    func endWithoutWords(_ take: Take, _ problem: ListeningProblem?) {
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

    // MARK: When nobody answers

    func giveUpStarting() {
        guard let take, case .opening = state else { return }
        disconnect(take)
        take.hear(take.session.cancel())
        self.take = nil
        show(.cannotRecord)
    }

    func giveUpWaiting() {
        guard let take = leaving ?? take else { return }
        disconnect(take)
        take.hear(take.session.cancel())
        finish(DictationResult(heard: "", text: "", mode: mode, seconds: take.session.seconds), take)
    }

    func checkMicrophone() {
        guard let take, state.isListening else { return }
        let seconds = take.session.seconds
        if seconds != progress.seconds { progress = (seconds, now) }
        if now - progress.at >= Limit.stalled { return stop() }
        if Int(seconds) != secondsSpoken { secondsSpoken = Int(seconds) }
        alarms[.pulse] = now + 0.25
    }
}
