import AVFAudio
import SwiftUI
import UIKit

/// The keyboard: the talk bar above, the keys below, and the field of whatever app is underneath.
final class KeyboardController: UIInputViewController {
    private let shape = KeyboardShape()
    private lazy var speech = KeyboardSpeech(
        hasFullAccess: { [weak self] in self?.hasFullAccess ?? false },
        isFieldPrivate: { [weak self] in self?.field.isPrivate ?? false })
    private let spelling = SystemSpelling()
    private let keys = KeySurface()
    private lazy var feel = KeyboardFeel(view)
    private lazy var field = ProxyField(self)
    private lazy var typing = KeyTyping(
        field: field, engine: TypingEngine(vocabulary: Vocabulary().load(), spelling: spelling),
        bar: bar)
    private let desk = EmojiDesk { EmojiList.bundled() }
    private var panel: EmojiPanel?
    private lazy var opener = AppOpener { [weak self] in self }
    private lazy var bar = BarModel(.init(
        field: ProxyField(self, onWrite: { [weak self] in self?.lookSoon() }), inPlace: { [speech] in speech.inPlace }, app: speech.app,
        isAppReady: { [speech] in speech.app.isAvailable },
        clean: { [speech] in await speech.clean($0, mode: $1) },
        rules: { [speech] in speech.cleanByRules($0, mode: $1) },
        unclaimed: { [speech] in speech.app.unclaimed },
        microphoneNeverAsked: { AVAudioApplication.shared.recordPermission == .undetermined },
        open: { [weak self] in self?.opener.open($0) },
        feel: { [weak self] in self?.play($0) },
        practiced: { Preferences().note($0) },
        announce: { UIAccessibility.post(notification: .announcement, argument: $0) },
        started: { [speech] in speech.note($0) }))
    private lazy var face = UIHostingController(rootView: KeyboardFace(
        model: bar, shape: shape, desk: desk,
        onPull: { [weak self] in self?.pull(up: $0, speed: $1) ?? false },
        onChoose: { [weak self] in
            self?.feel.play(.character)
            self?.typing.choose($0)
        },
        onCompact: { [weak self] in self?.handle(.resize(.compact)) }))
    private lazy var height = view.heightAnchor.constraint(equalToConstant: Tokens.Size.compactHeight)

    private var isShown = false
    private var swipes = true
    /// Whether the field was private when the keyboard last asked the app for its words.
    private var wasPrivate = false
    private var numbersFor: UUID?
    private var look: Task<Void, Never>?

    // MARK: Building

    override func loadView() { view = KeyboardView() }

    override func viewDidLoad() {
        super.viewDidLoad()
        holdHeight()
        addChild(face)
        face.sizingOptions = []
        face.safeAreaRegions = []
        face.view.backgroundColor = .clear
        view.addSubview(face.view)
        face.didMove(toParent: self)
        // Above the bar, so that a key’s popover is not cut off.
        view.addSubview(keys)

        keys.shown = shape.size == .compact ? .compact : .letters
        keys.thumbs = KeyboardMemory().thumbs
        keys.onEvent = { [weak self] in self?.handle($0) }
        keys.onPress = { [weak self] in self?.feel.play($0) }
        keys.onKeyboardList = { [weak self] in self?.handleInputModeList(from: $0, with: $1) }
        keys.onNextKeyboard = { [weak self] in self?.advanceToNextInputMode() }
        keys.globe.addTarget(self, action: #selector(handleInputModeList(from:with:)), for: .allTouchEvents)
        desk.onChoose = { [weak self] in self?.typing.press(.character($0, candidates: [:])) }
        desk.isPrivate = { [weak self] in self?.field.isPrivate ?? false }
        typing.onChange = { [weak self] in
            self?.keys.follow($0)
            self?.readReturnKey()
        }
        // iOS answers on a queue of its own.
        requestSupplementaryLexicon { @Sendable [spelling] lexicon in
            Task { @MainActor in spelling.learn(lexicon) }
        }

        registerForTraitChanges([UITraitPreferredContentSizeCategory.self, UITraitVerticalSizeClass.self]) {
            (self: Self, _: UITraitCollection) in self.readTraits()
        }
        follow(.NSExtensionHostDidEnterBackground) { $0.leave() }
        follow(.NSExtensionHostDidBecomeActive) { $0.arrive() }
    }

    /// iOS goes by our height only when something inside is tied to the edges. With views placed by
    /// hand alone it adds 228 points above the bar.
    private func holdHeight() {
        let edges = UIView()
        edges.isUserInteractionEnabled = false
        edges.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(edges)
        NSLayoutConstraint.activate([
            edges.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            edges.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            edges.topAnchor.constraint(equalTo: view.topAnchor),
            edges.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        // The app may ask for a height of its own while the keyboard arrives.
        height.priority = UILayoutPriority(999)
        height.isActive = true
    }

    /// The app underneath can leave the screen without a word to its keyboard.
    private func follow(_ name: Notification.Name, _ action: @escaping (KeyboardController) -> Void) {
        Task { [weak self] in
            for await _ in NotificationCenter.default.notifications(named: name).map({ _ in () }) {
                guard let self else { return }
                if viewIfLoaded?.window != nil { action(self) }
            }
        }
    }

    // MARK: Coming and going

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        // Dictate is the microphone here. iOS leaves its own out, but not when told any earlier.
        hasDictationKey = true
        let preferences = Preferences()
        swipes = preferences.swipeToType
        keys.allowsSwiping = swipes
        typing.corrects = preferences.autoCorrection
        typing.capitalizes = preferences.autoCapitalization
        (view as? KeyboardView)?.enableInputClicksWhenVisible = preferences.keyClicks
        feel.playsClicks = preferences.keyClicks
        feel.hasFullAccess = hasFullAccess
        feel.keysTap = hasFullAccess && preferences.haptics
        readTraits()
        readField()
        typing.fieldChanged()
        // Known already, and better there from the start than popping up.
        if hasFullAccess { speech.preparePage(in: view) } else { arrive() }
        height.constant = wantedHeight
    }

    /// Only now is it certain how the phone is held.
    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        readTraits()
        height.constant = wantedHeight
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        arrive()
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        leave()
    }

    override func didReceiveMemoryWarning() {
        super.didReceiveMemoryWarning()
        // What can be read again in a moment goes. The page that listens stays: see `KeptMicrophone`.
        speech.runLow()
        TypingData.bundled?.letGoOfSwipes()
        if desk.place == .away { dropPanel() }
    }

    private func arrive() {
        guard !isShown else { return }
        isShown = true
        feel.wake()
        bar.isVoiceOverRunning = UIAccessibility.isVoiceOverRunning
        askApp()
        guard hasFullAccess else { return }
        speech.prepare(in: view)
        Preferences().keyboardSeen = .now
    }

    /// The app may have gone on while iOS had this keyboard suspended.
    private func askApp() {
        wasPrivate = field.isPrivate
        speech.app.look()
        bar.handle(.appeared(hasFullAccess: hasFullAccess))
    }

    private func leave() {
        guard isShown else { return }
        isShown = false
        feel.rest()
        KeyboardMemory().thumbs = keys.thumbs
        dropPanel()
        bar.handle(.hidden)
        // iOS suspends a hidden keyboard at once unless it says that it still has work to do.
        let isDone = DispatchSemaphore(value: 0)
        if bar.isBusy { Self.stayAwake(until: isDone) }
        Task { [bar, weak self, speech] in
            while bar.isBusy { try? await Task.sleep(for: .milliseconds(50)) }
            isDone.signal()
            if self?.isShown != true { speech.release() }
        }
    }

    /// The block runs on a thread of iOS’s own, and once more when time is up.
    private nonisolated static func stayAwake(until isDone: DispatchSemaphore) {
        ProcessInfo.processInfo.performExpiringActivity(withReason: "Saving the last words") { isExpired in
            if isExpired { isDone.signal() } else { _ = isDone.wait(timeout: .now() + 15) }
        }
    }

    /// iOS keeps this process for the next app, and SwiftUI keeps the view it drew the bar in. Taken
    /// apart here, or the keys and the emoji of every app that was closed would stay in memory.
    isolated deinit {
        // Asking for the bar would make it now, and nothing may point weakly at what is going away.
        guard isViewLoaded else { return }
        face.view.removeFromSuperview()
        keys.removeFromSuperview()
        panel?.removeFromSuperview()
    }

    // MARK: Layout

    /// iOS calls this again whenever something read here changes.
    override func updateProperties() {
        super.updateProperties()
        let isCovered = bar.isChoosingMode || bar.state == .fullAccessSteps || desk.place == .panel
        showPanel(desk.place == .panel && !bar.isChoosingMode && bar.state != .fullAccessSteps)
        if keys.allowsSwiping != (swipes && desk.place != .search) { keys.allowsSwiping = swipes && desk.place != .search }
        if keys.isUserInteractionEnabled == isCovered {
            keys.isUserInteractionEnabled = !isCovered
            keys.accessibilityElementsHidden = isCovered
            UIView.animate(withDuration: Tokens.Seconds.change) { self.keys.alpha = isCovered ? 0 : 1 }
        }
        // Not from in here: animating lays out, and this is the step before layout.
        if wantedHeight != height.constant { DispatchQueue.main.async { [weak self] in self?.changeHeight() } }
    }

    private var wantedHeight: CGFloat { shape.metrics.keyboardHeight(isTall: bar.state.isTall) }

    private func changeHeight() {
        guard wantedHeight != height.constant else { return }
        height.constant = wantedHeight
        view.setNeedsLayout()
        guard view.window != nil else { return }
        let settle = { [view] in _ = (view?.superview ?? view)?.layoutIfNeeded() }
        if UIAccessibility.isReduceMotionEnabled {
            settle()
        } else {
            UIView.animate(
                springDuration: Tokens.Seconds.grow, bounce: 0, options: .allowUserInteraction, animations: settle)
        }
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        // Only right at layout time, and never on a phone that shows a globe of its own.
        if keys.showsGlobe != needsInputModeSwitchKey { keys.showsGlobe = needsInputModeSwitchKey }
        let metrics = shape.metrics
        let room = view.bounds.inset(by: view.safeAreaInsets)
        // A phone lying down has the whole width, like Apple’s keyboard. An iPad does not.
        let width = shape.isLandscape ? room.width : min(room.width, Tokens.Size.keyboardWidth)
        let left = room.midX - width / 2
        // From the bottom up: iOS sometimes adds a strip above, and the bar stays with its keys.
        let whole = metrics.keyboardHeight(isTall: bar.state.isTall)
        face.view.frame = CGRect(x: left, y: view.bounds.maxY - whole, width: width, height: whole)
        // Over the bar too, for the popovers of the top row. Not taller with the bar: the keys would jump.
        let resting = metrics.keyboardHeight(isTall: false)
        keys.frame = CGRect(x: left, y: view.bounds.maxY - resting, width: width, height: resting)
        placePanel()
    }

    private func readTraits() {
        shape.isLandscape = traitCollection.userInterfaceIdiom == .phone && traitCollection.verticalSizeClass == .compact
        shape.isPad = traitCollection.userInterfaceIdiom == .pad
        shape.textStep = switch traitCollection.preferredContentSizeCategory {
        case let size where size >= .extraExtraExtraLarge: 3
        case .extraExtraLarge: 2
        case .extraLarge: 1
        default: 0
        }
        view.setNeedsLayout()
    }

    // MARK: Keys

    private func handle(_ event: KeyEvent) {
        if desk.take(event) { return }
        switch event {
        case .emoji:
            keys.shown = .letters
            // A message makes room for the search, as it does for a letter. A dictation goes on.
            if bar.state.talk == nil, !bar.state.isFinishing { bar.handle(.typed) }
            desk.open()
        case .show(let layer):
            // Numbers need more rows than the compact keyboard has.
            if layer != .compact, shape.size == .compact { resize(to: .full) }
            show(layer)
        case .resize(let size):
            resize(to: size)
            show(size == .compact ? .compact : .letters)
        case .returnKey where !returnKey.isEnabled:
            break
        default:
            typing.press(event)
            // iOS does not say when our own delete emptied the field.
            if field.proxy?.enablesReturnKeyAutomatically == true { lookSoon() }
        }
    }

    private var returnKey: ReturnKey { field.returnKey(hasTyped: typing.hasTextBefore) }
    private func readReturnKey() { keys.returnKey = returnKey }

    private func pull(up distance: CGFloat, speed: CGFloat) -> Bool {
        let before = shape.size
        guard shape.pull(up: distance, speed: speed) else { return false }
        if shape.size != before {
            desk.close()
            show(shape.size == .compact ? .compact : .letters)
            play(.resized)
        }
        return true
    }

    private func resize(to size: KeyboardSize) {
        guard size != shape.size else { return }
        shape.change(to: size)
        play(.resized)
    }

    private func show(_ layer: KeyLayer) {
        guard layer != keys.shown else { return }
        UIView.transition(with: keys, duration: Tokens.Seconds.change, options: [.transitionCrossDissolve, .allowUserInteraction]) {
            self.keys.shown = layer
        }
    }

    private func play(_ moment: BarFeel) {
        if hasFullAccess, Preferences().haptics { feel.play(moment) }
    }

    // MARK: Emoji

    /// Made each time, in about 50 ms: kept, its pictures would take 6 MB that a dictation may need.
    private func showPanel(_ isOn: Bool) {
        guard isOn != (panel != nil) else { return }
        guard isOn else {
            panel?.removeFromSuperview()
            panel = nil
            return
        }
        let made = EmojiPanel(desk)
        made.onLetters = { [weak self] in self?.desk.close() }
        made.onEvent = { [weak self] in self?.handle($0) }
        made.onPress = { [weak self] in self?.feel.play($0) }
        view.insertSubview(made, belowSubview: keys)
        panel = made
        placePanel()
    }

    private func placePanel() {
        let top = keys.layout.top
        panel?.frame = CGRect(x: keys.frame.minX, y: keys.frame.minY + top, width: keys.frame.width, height: keys.frame.height - top)
    }

    private func dropPanel() {
        showPanel(false)
        desk.release()
    }

    // MARK: The field

    override func textDidChange(_ textInput: (any UITextInput)?) {
        super.textDidChange(textInput)
        readField()
        typing.fieldChanged()
        bar.handle(.fieldChanged)
        // Private words wait in the app until the keyboard is back over a private field, and iOS may
        // name the kind of the field only after the keyboard is there.
        if isShown, hasFullAccess, bar.state == .rest, field.isPrivate != wasPrivate { askApp() }
    }

    override func selectionDidChange(_ textInput: (any UITextInput)?) {
        super.selectionDidChange(textInput)
        typing.fieldChanged()
        bar.handle(.fieldChanged)
    }

    /// The bar wrote. iOS reports no change the keyboard made itself, and shift and the suggestions
    /// go by the text, and so does a name that is put right.
    private func lookSoon() {
        guard look == nil else { return }
        look = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(100))
            self?.look = nil
            self?.typing.fieldChanged()
            self?.bar.lookForName()
        }
    }

    private func readField() {
        typing.readRules()
        readReturnKey()
        keys.field = field.proxy.map { FieldKind($0) } ?? .text
        guard field.wantsNumbers else {
            if numbersFor != nil {
                numbersFor = nil
                let size = KeyboardMemory().size
                shape.change(to: size, isRemembered: false)
                show(size == .compact ? .compact : .letters)
            }
            return
        }
        // Once per field: the user may prefer letters after all.
        let id = field.fieldID ?? UUID()
        guard numbersFor == nil || field.fieldID != nil && numbersFor != id else { return }
        numbersFor = id
        desk.close()
        shape.change(to: .full, isRemembered: false)
        show(.numbers)
    }
}
