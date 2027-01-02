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
        /// A dictation in this process.
        var inPlace: () -> any Dictating
        /// The one the app runs for this keyboard, and whether it would start one now.
        var app: (any Dictating)?
        var isAppReady: () -> Bool = { false }
        /// The final text, a language model included. May take its time.
        var clean: (_ heard: String, _ mode: String) async -> String
        /// The final text by the rules alone, at once.
        var rules: (_ heard: String, _ mode: String) -> String
        var history = Dictations()
        var drafts = Drafts()
        /// What the app heard for a keyboard that is gone.
        var unclaimed: () -> LeftWords? = { nil }
        var preferences = Preferences()
        var vocabulary = Vocabulary()
        var clock: any BarClock = SystemClock()
        var leftovers = Leftovers.shared
        var microphoneNeverAsked: () -> Bool = { false }
        var open: (Destination) -> Void = { _ in }
        var feel: (BarFeel) -> Void = { _ in }
        /// Setup ticks off what the user has tried.
        var practiced: (Practice) -> Void = { _ in }
        var announce: (String) -> Void = { _ in }
        /// A dictation listens, or never got that far.
        var started: (Start) -> Void = { _ in }
    }

    /// How the last tap on Dictate went, for `StartNote`.
    struct Start: Equatable {
        /// Seconds from the tap to the first sound or to the end without one, and to when somebody was
        /// asked to listen.
        var total: TimeInterval
        var waited: TimeInterval
        var end: StartNote.End
        var isApp: Bool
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

    var state = BarState.rest {
        didSet {
            guard case .opening = oldValue else { return }
            switch state {
            case .opening: break
            case .listening: noteStart(.listening)
            case .notice: noteStart(.failed)
            default: noteStart(.stopped)
            }
        }
    }
    var isChoosingMode = false {
        didSet {
            if !isChoosingMode, privateOffer != nil {
                lastText = nil
                privateOffer = nil
            }
        }
    }
    var mode: String
    /// How far “Slide to cancel” follows the finger.
    var slide: CGFloat = 0
    var secondsSpoken = 0
    /// What Insert last would insert.
    var lastText: String?
    /// The field can change while the mode panel is open, even before we hear about it.
    @ObservationIgnored private var privateOffer: Take?
    var isTyping = false
    var hasFullAccess = true
    var suggestions: [Suggestion] = []
    /// The dictation the bar shows, or the one it can still take back.
    var take: Take? { didSet { take?.bar = self } }

    @ObservationIgnored let parts: Parts
    @ObservationIgnored var alarms = Alarms() { didSet { setAlarm() } }
    /// What still has to be written, while the field is slow to answer.
    @ObservationIgnored var writing: Goal?
    /// The words of an earlier dictation that never reached a field.
    var unplaced: Take? {
        get { parts.leftovers.unplaced }
        set { parts.leftovers.unplaced = newValue }
    }
    /// What Insert last offers of a keyboard that iOS ended.
    @ObservationIgnored private var left: LeftWords?
    @ObservationIgnored var isVoiceOverRunning = false
    @ObservationIgnored var isPressed = false
    @ObservationIgnored var followed: FollowedText?
    /// An earlier dictation still giving its last words. The next one waits for it.
    @ObservationIgnored var leaving: Take?
    /// The tap that is not answered yet, and when somebody was asked to listen for it.
    @ObservationIgnored var tap: (at: TimeInterval, asked: TimeInterval?, isApp: Bool)?
    @ObservationIgnored var progress = (seconds: 0.0, at: 0.0)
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
        case .fieldChanged:
            if privateOffer?.mayGo(into: parts.field) == false { isChoosingMode = false }
            lookAtField()
            lookForName()
        }
    }

    private func appear(_ hasFullAccess: Bool) {
        guard state.talk == nil, !state.isFinishing else { return }
        self.hasFullAccess = hasFullAccess
        parts.drafts.dropOld()
        mode = parts.preferences.mode
        guard hasFullAccess else { return show(.needsFullAccess) }
        // One that this keyboard has let go of was meant for the field it was spoken into.
        if let app = parts.app, leaving?.session !== app {
            if app.isActive { return adopt(app) }
            // The app finished while the user was on the way back.
            app.onFinish = { [weak self] in self?.receive($0, from: app) }
        }
        if let left = parts.leftovers.take, left.fieldID == parts.field.fieldID, !left.isDelivered {
            parts.leftovers.take = nil
            take = left
            return show(.wordsSafe(afterClosing: true))
        }
        state = .rest
    }

    private func hide() {
        isPressed = false
        isChoosingMode = false
        isTyping = false
        writing = nil
        followed = nil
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
        case .inserted, .undoable:
            // Undo was half way.
            if take?.live.isCut == true { parts.leftovers.take = take }
        default: break
        }
        take = nil
        state = .rest
        if let app = parts.app, leaving?.session !== app { app.onFinish = nil }
    }

    // MARK: Modes and earlier words

    private func chooseMode() {
        if state.isFinishing || state == .fullAccessSteps { return }
        isChoosingMode.toggle()
        guard isChoosingMode else { return }
        isTyping = false
        left = isBusy ? nil : newestLeft
        lastText = state.talk == nil ? left?.text ?? textToOffer() : nil
    }

    /// With History off. With History on they are in there.
    private var newestLeft: LeftWords? {
        guard hasFullAccess, !parts.preferences.saveHistory else { return nil }
        return [parts.unclaimed(), parts.drafts.newest].compactMap { $0 }.filter { $0.id != unplaced?.id }
            .max { $0.at < $1.at }
    }

    private func textToOffer() -> String? {
        guard let unplaced, unplaced.isPrivate else { return newestText ?? unplaced?.text }
        guard unplaced.mayGo(into: parts.field) else { return newestText }
        privateOffer = unplaced
        return unplaced.text
    }

    private var newestText: String? {
        guard hasFullAccess, parts.preferences.saveHistory else { return nil }
        return parts.history.newest()?.text
    }

    private func insertLast() {
        if privateOffer?.mayGo(into: parts.field) == false {
            isChoosingMode = false
            return
        }
        guard state.talk == nil, !state.isFinishing, let lastText else { return }
        isChoosingMode = false
        endStepBack()
        var live = LiveField(field: parts.field, allowsLive: true)
        _ = live.write(lastText, to: parts.field, at: now, isLast: true)
        if let unplaced, unplaced.text == lastText {
            unplaced.wordsInField = unplaced.heard ?? unplaced.words
            unplaced.markDelivered()
            self.unplaced = nil
        }
        if let left, left.text == lastText {
            left.settle()
            // When the app had all the words, the keyboard's draft has some of the same.
            if let draft = parts.drafts.newest, draft.at < left.at { draft.settle() }
            self.left = nil
        }
        parts.feel(.inserted)
    }

    // MARK: Keys and the field

    private func type() {
        if !isTyping { isTyping = true }
        alarms[.typing] = now + Limit.typingPause
        switch state {
        case .opening, .listening:
            leave(.typedOver)
        case .finishing:
            if let take, take.heard != nil { typeOverCleaning(take) } else { leave(.typedOver) }
        // It came because somebody goes on typing, and is there to be read.
        case .notice(.learned, _): break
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
        keepUnplaced()
        take = nil
        state = .rest
    }

    /// Words that are not in the field, or not all of them any more, stay under Insert last.
    func keepUnplaced() {
        if case .notice(.wordsSafe, _) = state { unplaced = take }
        if take?.live.isCut == true { unplaced = take }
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
        case .draft: if let take, take.heard == nil { saveDraft(take) }
        case .rewriting: if state.isFinishing { state = .finishing(isSlow: true) }
        case .rewriterBudget: if let take, take.text != nil { place(take) }
        case .result: giveUpWaiting()
        case .write: if let writing { write(writing) }
        case .confirmation: confirmed()
        case .stepBack, .notice: endStepBack()
        case .appOpens: if case .notice(let notice, _) = state { state = .notice(notice, didNotOpen: true) }
        case .emptied: endIfSent()
        case .moved: if let take, writing == nil, !take.isShown(in: parts.field) { endStepBack() }
        case .typing: isTyping = false
        }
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
