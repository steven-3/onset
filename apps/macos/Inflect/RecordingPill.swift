import AppKit
import InflectCore

extension HistoryEntry {
    var destinationName: String? {
        guard let app, !app.isSecureField else { return nil }
        let name = app.appName.trimmingCharacters(in: .whitespacesAndNewlines)
        return name.isEmpty ? nil : name
    }
}

enum PillState: Equatable {
    case hint(String, String, Activation)
    case listening(RecordingTrigger, String)
    case working(String)
    case talking, heard(ready: Bool), missed(String)
    enum Destination: Equatable {
        case app(String?), clipboard
        /// The first start of a new version of Onset.
        case version(String)
        func title(style: Style?) -> String {
            switch self {
            case .app(let name): formatDeliveryConfirmation(pasted: true, appName: name, style: style)
            case .version(let version): updateLine(line: .done(version: version))
            case .clipboard: formatDeliveryConfirmation(pasted: false, appName: nil, style: style)
            }
        }
    }
    case inserted(Destination, style: Style? = nil)
    /// A name the user corrected in the pasted text.
    case learned(LearnedWord)
    /// Words that were not pasted, who kept typing private, and whether History has them yet.
    case notPasted(NotPastedReason, blockedBy: String? = nil, saved: Bool = true)
    case permission(PermissionKind), noModel, error(String)
    /// News of a T3 Code thread, the calendar or the reminders. It gives way to everything else.
    case alert(HelperAlert), update(String)

    var badge: Buddy.Badge? {
        switch self {
        case .update: Buddy.Badge(pose: .idle, symbol: "arrow.down.circle.fill", ink: Ink.buddyAdded)
        case .heard: .thinking
        case .missed: .failed
        case .alert(let alert): .forAlert(alert)
        default: nil
        }
    }

    var buddy: Buddy? { self == .talking ? .listening : badge?.pose }

    var listening: Bool {
        switch self {
        case .listening, .talking: true
        default: false
        }
    }

    var completed: Bool {
        if case .inserted = self { true } else { false }
    }

    /// The whole message, for VoiceOver and the tooltip.
    var message: String {
        switch self {
        case let .hint(key, mode, activation): "\(shortcutHint(shortcut: key, activation: activation)), \(mode)"
        case let .listening(trigger, mode): (trigger == .handsFree ? "Listening hands-free, " : "Listening, ") + mode
        case .working(let stage): stage
        case .talking: CoreCopy.talkToOnset + ", " + CoreCopy.statusListening
        case .update(let version): updateLine(line: .ready(version: version))
        case .heard: CoreCopy.askThinking
        case .missed(let reason): reason
        case .inserted(let destination, let style): destination.title(style: style)
        case .learned(let word): learnedWord(term: word.term)
        case let .notPasted(reason, blockedBy, saved):
            notPastedLine(reason: reason.record, blockedBy: blockedBy, saved: saved)
        case .permission(let kind): "\(kind.rawValue) is off"
        case .noModel: CoreCopy.statusNoSpeechModel
        case .error(let error): error
        case .alert(let alert):
            ([alert.headline, alert.line] + alert.rows.map { "\($0.when) \($0.title)".trimmingCharacters(in: .whitespaces) }).filter { !$0.isEmpty }.joined(separator: ". ")
        }
    }
}

extension HelperAlert {
    var headline: String { what.isEmpty ? title : title + " " + what }
}

final class RecordingPill {
    private let engine: any EngineClient
    private let chooseModel: () -> Void
    private let panel = FloatingPanel()
    var menuFrame: CGRect? {
        didSet {
            panel.menuFrame = menuFrame
            if panel.isVisible, state != nil { place(on: panel.currentScreen()) }
        }
    }
    private let view: PillView
    private var words = ""
    private var waveform = Waveform()
    private var pending: Task<Void, Never>?
    private var stage: String?
    /// What is said now is for Onset itself.
    private var talking = false
    private var dismissal: Task<Void, Never>?
    private enum Delivery { case pending, delivering, fallback }
    private var delivery = Delivery.pending
    private(set) var state: PillState?
    /// The bar shows a dictation or a message about one.
    var busy: Bool {
        // Whatever the bar shows gives way to the card that says that Buddy listens.
        if chatting {
            // Trouble during it is read first. Its card says too that the microphone is on.
            if isTroubled, case .missed = state { return true }
            return false
        }
        return switch state {
        case nil, .alert, .heard(ready: true): false
        default: true
        }
    }
    /// Something went wrong while the chat was open.
    private var isTroubled = false
    /// The live chat is open. Its card is an alert of the desk, and says all the time that Buddy listens.
    var chatting = false {
        didSet {
            guard chatting != oldValue else { return }
            if chatting {
                waveform = Waveform()
                talking = false
                isTroubled = false
            }
            view.update(waveform.levels)
            view.chat = chatting
            onIndicatorChange?()
        }
    }
    /// What Buddy does in the menu bar, and the words for it.
    var buddy: (Buddy, String)? {
        if chatting { return (.listening, PillState.talking.message) }
        return state.flatMap { state in state.buddy.map { ($0, state.message) } }
    }
    /// `busy` changed, or may have.
    var onBusyChange: (() -> Void)?
    var onAlertHover: ((Bool) -> Void)?
    var openUpdate: (() -> Void)?
    var onFollowUp: ((String) -> Void)?
    var onHeld: ((_ pinned: Bool, _ words: Bool) -> Void)?
    var onWritten: ((_ draft: UInt64, _ text: String) -> Void)?
    var onAlertAction: ((PillView.Action) -> Void)?
    var announce: (String) -> Void = { message in
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [
            .announcement: message, .priority: NSAccessibilityPriorityLevel.medium.rawValue
        ])
    }
    /// The small menu of a card, while it is open.
    private var more: NSMenu?
    /// Opens that menu below its button. A check picks from it by itself.
    var openMore: (NSMenu, NSView) -> Void = { menu, button in
        menu.popUp(positioning: nil, at: CGPoint(x: button.frame.minX, y: button.frame.minY - Space.unit), in: button.superview)
    }
    /// The dictation the bar offers to copy, only while it does.
    private var notPasted: HistoryEntry?
    /// Learned words the bar has not told yet, because it was showing something else.
    private var learned: [LearnedWord] = []
    var onIndicatorChange: (() -> Void)?
    var onUndo: (() -> Void)?

    init(engine: any EngineClient, chooseModel: @escaping () -> Void) {
        self.engine = engine
        self.chooseModel = chooseModel
        let state = PillState.listening(.hold, Self.mode(engine))
        let view = PillView(state, initial: .opening(.init(state: state)))
        self.view = view
        view.action = { [weak self] action in self?.perform(action) }
        view.onHover = { [weak self] over in self?.onAlertHover?(over) }
        view.onFollowUp = { [weak self] in self?.onFollowUp?($0) }
        view.onHeld = { [weak self] in self?.onHeld?($0, $1) }
        view.onWritten = { [weak self] in self?.onWritten?($0, $1) }
        view.onKeyboard = { [engine] in engine.ownField($0) }
        view.onCardSettled = { [weak self] in
            guard let self, panel.isVisible, panel.frame.height > self.view.intrinsicContentSize.height else { return }
            place(on: panel.currentScreen())
        }
        view.onResize = { [weak self] in
            guard let self, panel.isVisible else { return }
            place(on: panel.currentScreen())
        }
        view.wantsLayer = true
        panel.setContentSize(view.intrinsicContentSize)
        panel.contentView = view
        panel.displayIfNeeded()
    }

    /// The name of a mode, or of the one a dictation starts in. On Auto the app may choose another one.
    private static func mode(_ engine: any EngineClient, _ id: ModeId? = nil) -> String {
        let settings = engine.settings
        return settings.modeName(id ?? settings.mode)
    }

    func hint() {
        guard state == nil || state?.completed == true else { return }
        show(.hint(engine.settings.hotkey.display, engine.settings.pickedName, engine.settings.activation), for: .milliseconds(DesignTokens.DurationMs.hint))
    }

    /// Shows this alert, or none any more. While the bar is busy nothing happens: `onBusyChange` asks again.
    func tell(_ alert: HelperAlert?, question: String = "", threads: ThreadExtras? = nil) {
        guard let alert else {
            if !busy, state != nil { hide() }
            return
        }
        guard !busy, state != .alert(alert) || view.threads != threads else { return }
        let isNew = state != .alert(alert)
        view.threads = threads
        // The words of the question stay while the card says what goes on.
        let said = question.isEmpty && state?.buddy != nil ? view.question : question
        show(.alert(alert), question: alert.mark == .asking ? said : "")
        // Wait for the finished answer. Reading each fragment would interrupt the previous one.
        if !isNew || alert.mark == .asking || (alert.mark == .answer && alert.button.isEmpty) { return }
        announce(PillState.alert(alert).message)
    }

    func shows(_ thread: String) -> Bool {
        if case .alert(let alert) = state { alert.step == .open(id: thread) } else { false }
    }

    /// Nothing of it is on the screen, also not on its way out.
    var isGone: Bool { !panel.isVisible }

    /// The card stays where it is, and its button says so.
    func copiedFromChat() {
        view.showCopied()
        announce(PillState.inserted(.clipboard).message)
    }

    func copied() { show(.inserted(.clipboard), for: .milliseconds(DesignTokens.DurationMs.confirmation)) }

    func offerUpdate(_ version: String) {
        guard state == nil else { return }
        show(.update(version), for: .milliseconds(DesignTokens.DurationMs.helperNews))
        announce(PillState.update(version).message)
    }

    func updated(to version: String) {
        guard state == nil else { return }
        show(.inserted(.version(version)), for: .milliseconds(DesignTokens.DurationMs.hint))
    }

    /// The whole take, on one line. Cutting it to its last characters here would
    /// slide the text under the bar and move every line break as the user speaks.
    static func preview(_ text: String) -> String {
        // Most takes hold no line break. Do not copy the whole take three times to find that out.
        guard text.utf8.contains(where: { $0 == 10 || $0 == 13 }) else { return text }
        return text.replacingOccurrences(of: "\r\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
            .replacingOccurrences(of: "\n", with: " ")
    }
    static let processingDelay: Duration = .milliseconds(DesignTokens.DurationMs.processingDelay)

    private func processing(_ label: String) {
        stage = label
        if case .working = state { show(.working(label)); return }
        guard pending == nil else { return }
        pending = Task { [weak self] in
            try? await Task.sleep(for: Self.processingDelay)
            guard !Task.isCancelled, let self, let stage else { return }
            show(.working(stage))
        }
    }

    /// A dictation into a field of the card. The card, the field and the keyboard stay, and the words come as a paste.
    private func receiveInField(_ event: EngineEvent) -> Bool {
        if case .dictationFinished(let entry) = event, entry.destinationName == CoreCopy.buddyName,
           engine.settings.paste.pasteAtCursor, delivery != .fallback {
            view.take = nil
            delivery = .pending
            return true
        }
        if case .statusChanged(.recording) = event, view.take == nil {
            guard case .alert = state, view.editing, !talking, !chatting else { return false }
            waveform = Waveform()
            view.update(waveform.levels)
            delivery = .pending
            view.take = .listening
            return true
        }
        guard view.take != nil else { return false }
        switch event {
        case .statusChanged(.recording): view.take = .listening
        case .statusChanged(.transcribing): view.take = .working(CoreCopy.statusTranscribing)
        case .statusChanged(.polishing): view.take = .working(CoreCopy.statusRewriting)
        case .statusChanged(.delivering):
            delivery = .delivering
            view.take = .working(CoreCopy.statusInserting)
        case .statusChanged(.loadingModel), .partialText, .styleChosen: break
        case .audioLevel(let level):
            waveform.append(level.rms)
            view.update(waveform.levels)
        case .statusChanged(.ready):
            view.take = nil
            delivery = .pending
        case .statusChanged, .error, .dictationFinished, .dictationSaved, .dictationUnsaved:
            // Trouble, or words that went elsewhere because the user did. The bar says it in the place of the card.
            view.take = nil
            return false
        default: return false
        }
        return true
    }

    /// The chat is a recording that goes on while its card shows other things.
    private func receiveInChat(_ event: EngineEvent) -> Bool {
        guard chatting else { return false }
        switch event {
        case .statusChanged(.recording): break
        case .audioLevel(let level):
            waveform.append(level.rms)
            view.update(waveform.levels)
        case .partialText(let text): view.heard = Self.preview(text)
        case .error(let message):
            // Also trouble that has nothing to do with the chat comes here, and then the microphone stays on. Only
            // `chatEnded` takes the sign away.
            isTroubled = true
            trouble(.missed(message))
        default: return false
        }
        return true
    }

    func receive(_ event: EngineEvent) {
        if receiveInField(event) || receiveInChat(event) { return }
        switch event {
        case .statusChanged(let status):
            switch status {
            case .recording(let trigger):
                if state == .talking { return }
                if case .listening(let previous, _) = state {
                    if previous == trigger { return }
                } else {
                    words = ""
                    waveform = Waveform()
                    delivery = .pending
                }
                show(talking ? .talking : .listening(trigger, Self.mode(engine)))
            case .transcribing:
                if state == .talking { show(.heard(ready: false)) }
                else { processing(CoreCopy.statusTranscribing) }
            case .polishing: processing(CoreCopy.statusRewriting)
            case .delivering:
                delivery = .delivering
                processing(engine.settings.paste.pasteAtCursor ? CoreCopy.statusInserting : CoreCopy.statusCopying)
            case .ready, .loadingModel:
                // The Mac can report missing shortcut access as soon as delivery finishes.
                if delivery == .delivering { delivery = .pending }
                switch state {
                case .heard(ready: false):
                    // Ready precedes the transcript. Only a cancelled or empty take sends no reply.
                    talking = false
                    show(.heard(ready: true), for: Self.processingDelay)
                case .talking, .listening, .working, .permission, .noModel: hide()
                default: break
                }
            case .needsPermission(let kind):
                if delivery == .delivering { delivery = .fallback }
                if case .error = state, delivery == .fallback { return }
                if state?.completed != true { trouble(.permission(kind)) }
            case .noModel: trouble(.noModel)
            }
        case .talkStarted: talking = true
        case .styleChosen(let choice):
            // Auto picked a mode for the app. VoiceOver and the tooltip name that one.
            guard case .listening(let trigger, _) = state else { return }
            show(.listening(trigger, Self.mode(engine, ModeId(choice.modeId))))
        case .partialText(let text):
            guard state?.listening == true, stage == nil, !text.isEmpty else { return }
            words = Self.preview(text)
            let height = view.intrinsicContentSize.height
            view.hear(words)
            if state == .talking, height != view.intrinsicContentSize.height { place(on: panel.currentScreen()) }
            panel.ignoresMouseEvents = !view.hasActions
        case .audioLevel(let level):
            guard state?.listening == true else { return }
            waveform.append(level.rms)
            view.update(waveform.levels)
        case .dictationFinished(let entry):
            let pasted = engine.settings.paste.pasteAtCursor && delivery != .fallback
            delivery = .pending
            let style = entry.style.flatMap { $0.appChanged ? nil : $0.style }
            show(.inserted(pasted ? .app(entry.destinationName) : .clipboard, style: style), for: .milliseconds(DesignTokens.DurationMs.confirmation))
        case .dictationSaved(let entry):
            // A save can arrive during a later take. Only update a pending delivery failure.
            refused(entry, saved: true)
        case .dictationUnsaved(let entry):
            refused(entry, saved: false)
        case .wordLearned(let word):
            learned.append(word)
            tellLearned()
        case .error(let message):
            if delivery == .delivering { delivery = .fallback }
            trouble(talking ? .missed(message) : .error(message))
        default: break
        }
    }

    private func refused(_ entry: HistoryEntry, saved: Bool) {
        guard case .notPasted(let reason) = entry.status, delivery == .fallback else { return }
        delivery = .pending
        show(.notPasted(reason, blockedBy: entry.blockedBy, saved: saved),
             for: .milliseconds(DesignTokens.DurationMs.notPasted))
        notPasted = entry
    }

    private func trouble(_ value: PillState) { show(value, for: .milliseconds(DesignTokens.DurationMs.notice)) }

    /// One learned word at a time, and never in the place of a dictation or a message.
    private func tellLearned() {
        guard state == nil, !learned.isEmpty else { return }
        show(.learned(learned.removeFirst()), for: .milliseconds(DesignTokens.DurationMs.notice))
    }

    private func show(_ value: PillState, for duration: Duration? = nil, question: String = "") {
        if case .alert = value {} else {
            more?.cancelTracking()
            view.threads = nil
        }
        pending?.cancel()
        pending = nil
        dismissal?.cancel()
        let previous = state
        let wasBusy = busy
        state = value
        notPasted = nil
        switch value {
        case .listening, .talking: stage = nil
        case .working, .heard: break
        default: words = ""; stage = nil; talking = false
        }
        let display = panel.currentScreen()
        view.wrap(around: notch(on: display))
        let size = view.intrinsicContentSize
        view.show(value, words: question.isEmpty ? words : Self.preview(question), levels: waveform.levels, appearing: !panel.isVisible)
        panel.ignoresMouseEvents = !view.hasActions
        // A final answer can lose an unfinished sentence. Give the ink time to contract before
        // cutting the window down to size, so the bottom edge never jumps.
        let sameCard = panel.isVisible && previous?.buddy != nil && value.buddy != nil
        if !sameCard || (view.intrinsicContentSize != size && view.intrinsicContentSize.height >= view.displayed.height) {
            place(on: display)
        }
        if (previous?.completed == true) != value.completed || previous?.buddy != value.buddy { onIndicatorChange?() }
        if let duration {
            dismissal = Task { [weak self] in
                try? await Task.sleep(for: duration)
                if !Task.isCancelled { self?.hide() }
            }
        }
        if busy && !wasBusy { onBusyChange?() }
    }

    private func notch(on display: NSScreen?) -> CGSize? {
        display.flatMap { ScreenLayout($0).hold(avoiding: menuFrame) }
    }

    private func place(on display: NSScreen?) {
        view.wrap(around: notch(on: display))
        panel.show(view, size: view.intrinsicContentSize, on: display)
    }

    /// The next words go to the app in front. What is typed on the card stays.
    func letGoOfKeyboard() { panel.letGoOfKeyboard() }

    private func hide() {
        pending?.cancel()
        pending = nil
        dismissal?.cancel()
        let wasComplete = state?.completed == true
        let hadBuddy = state?.buddy != nil
        state = nil
        notPasted = nil
        delivery = .pending
        words = ""
        stage = nil
        talking = false
        panel.ignoresMouseEvents = true
        view.disappear { [weak self, menuFrame] in
            guard let self else { return }
            panel.hide()
            // A popup change during the fade missed the hidden panel's pre-sizing.
            // An alert left it at another size than a dictation needs.
            if menuFrame != self.menuFrame || hadBuddy { panel.menuFrame = self.menuFrame }
            tellLearned()
            onBusyChange?()
        }
        if wasComplete || hadBuddy { onIndicatorChange?() }
    }

    /// The card stays while the menu is open.
    private func showMore() {
        guard more == nil, let button = view.button(for: .more) else { return }
        let menu = NSMenu()
        let stop = NSMenuItem(title: CoreCopy.agendaStop, action: #selector(stopKind), keyEquivalent: "")
        stop.target = self
        menu.addItem(stop)
        more = menu
        onAlertHover?(true)
        openMore(menu, button)
        more = nil
        onAlertHover?(false)
    }

    @objc private func stopKind() { perform(.stopKind) }

    private func perform(_ action: PillView.Action) {
        do {
            switch action {
            case .step, .later, .stopKind, .thread, .source, .pickReminder, .pickFile: onAlertAction?(action)
            case .more: showMore()
            case .dismiss:
                if case .alert = state { onAlertAction?(.dismiss) }
                else { hide() }
            case .openUpdate:
                hide()
                openUpdate?()
            case .pin, .send, .option, .sendDraft: break
            case .undo:
                if case .learned(let word) = state { try engine.undoLearned(word) }
                hide()
                onUndo?()
            case .copyAnswer:
                guard case .alert(let alert) = state else { break }
                switch alert.step {
                case .copy(let text), .replace(let text): onAlertAction?(.step(.copy(text: text)))
                default: break
                }
            case .copy:
                guard let entry = notPasted, copyText(entry.finalText, concealed: entry.keptFromPasswordField) else { return }
                copied()
            case .stop: try engine.endDictation()
            case .cancel: try engine.cancelDictation()
            case .settings(let kind):
                try engine.openSettings(kind)
                hide()
            case .models:
                hide()
                chooseModel()
            }
        } catch { receive(.error(error.userMessage)) }
    }
}
