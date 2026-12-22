import UIKit

/// Every key of the keyboard as one view: it draws them and turns fingers into key events.
///
/// Give it the whole keyboard’s frame, above the bar: the strip of the bar lets touches through,
/// and the letters’ popovers may stand over it. `KeyTouches` decides what a touch means; this
/// class only passes touches on and draws what it says.
final class KeySurface: UIView {
    /// The keys on show. Setting it does not send an event.
    var shown: KeyLayer {
        get { touches.layout.layer }
        set {
            touches.show(newValue)
            refresh()
        }
    }
    var isShifted: Bool {
        get { touches.isShifted }
        set {
            guard newValue != touches.isShifted else { return }
            touches.isShifted = newValue
            refresh()
        }
    }
    var isCapsLocked: Bool {
        get { touches.isCapsLocked }
        set {
            guard newValue != touches.isCapsLocked else { return }
            touches.isCapsLocked = newValue
            refresh()
        }
    }
    /// "search", "send". The return symbol when nil.
    var returnKeyLabel: String? { didSet { if returnKeyLabel != oldValue { refresh() } } }
    var showsGlobe = false { didSet { if showsGlobe != oldValue { setNeedsLayout() } } }
    /// Off in the setting "Swipe to type", and always while VoiceOver runs.
    var allowsSwiping = true { didSet { updateSwiping() } }

    var onEvent: ((KeyEvent) -> Void)?
    /// For `handleInputModeList(from:with:)`: every touch on the globe, and the held Compact key.
    var onGlobe: ((UIView, UIEvent) -> Void)?

    private let touches: KeyTouches
    private let plates = KeyPlates()
    private let popover = KeyPopover()
    private let trail = SwipeTrail()
    /// Where the list of keyboards comes out. It draws nothing.
    private let listAnchor = UIView()
    private var listTouch: UITouch?
    private var latestEvent: UIEvent?
    private var timer: Timer?
    private var timerRings: TimeInterval = 0
    private var drawn = KeyLook()

    convenience init() { self.init(frame: .zero) }

    override init(frame: CGRect) {
        touches = KeyTouches(.letters, in: .init(size: CGSize(width: 402, height: Tokens.Size.fullHeight)))
        super.init(frame: frame)
        backgroundColor = .clear
        isMultipleTouchEnabled = true
        listAnchor.isUserInteractionEnabled = false
        addSubview(listAnchor)
        layer.addSublayer(plates.layer)
        addSubview(trail)
        layer.addSublayer(popover.layer)

        touches.onEvent = { [weak self] event in self?.send(event) }
        touches.onPress = { UIDevice.current.playInputClick() }
        touches.onKeyboardList = { [weak self] in self?.openKeyboardList() }
        registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitLegibilityWeight.self, UITraitDisplayScale.self,
                                 UITraitAccessibilityContrast.self]) { (surface: KeySurface, _) in surface.refresh() }
        NotificationCenter.default.addObserver(self, selector: #selector(updateSwiping),
                                               name: UIAccessibility.voiceOverStatusDidChangeNotification, object: nil)
        updateSwiping()
        addInteraction(UIPointerInteraction(delegate: self))
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("made in code only") }

    /// Takes over shift and the odds of the next letter after every change to the text.
    func follow(_ typing: some Typing) {
        touches.nextLetters = typing.nextLetters
        isShifted = typing.isShifted
        isCapsLocked = typing.isCapsLocked
    }

    var layout: KeyLayout { touches.layout }

    // MARK: Drawing

    override func layoutSubviews() {
        super.layoutSubviews()
        touches.place = KeyLayout.Place(
            size: bounds.size, sideInset: max(safeAreaInsets.left, safeAreaInsets.right),
            isLandscape: traitCollection.verticalSizeClass == .compact, showsGlobe: showsGlobe)
        trail.frame = bounds
        refresh()
    }

    private var style: KeyStyle {
        KeyStyle(traits: traitCollection, isLandscape: touches.place.isLandscape)
    }

    private func refresh() {
        // The model of a layer changes at once; what should move is animated on purpose.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        let faces = layout.keys.map {
            KeyFace($0, isShifted: isShifted, isCapsLocked: isCapsLocked, returnLabel: returnKeyLabel,
                    isLandscape: touches.place.isLandscape)
        }
        plates.show(layout, faces: faces, pressed: touches.look.pressed, style: style)
        trail.color = Tokens.Colors.accent.uiColor.resolvedColor(with: traitCollection)
        drawn = KeyLook()
        drawLook()
        elements = nil
    }

    /// Draws only what a touch changed.
    private func drawLook() {
        let look = touches.look
        if touches.look.isSwiping { trail.show(touches.path, in: layout) } else if drawn.isSwiping { trail.vanish() }
        guard look != drawn else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        plates.setPressed(look.pressed)
        if let options = look.options {
            popover.show(options, style: style)
        } else if let key = look.popover, layout.keys.indices.contains(key), traitCollection.userInterfaceIdiom != .pad {
            let face = KeyFace(layout.keys[key], isShifted: isShifted, isCapsLocked: isCapsLocked)
            popover.show(face, over: layout.keys[key].frame, in: bounds.width, style: style)
        } else {
            popover.hide()
        }
        CATransaction.commit()
        if look.isMovingCursor != drawn.isMovingCursor { plates.setFaded(look.isMovingCursor) }
        drawn = look
    }

    // MARK: Touches

    /// The strip above the keys belongs to the bar.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        bounds.contains(point) && point.y >= layout.top
    }

    override func touchesBegan(_ began: Set<UITouch>, with event: UIEvent?) {
        latestEvent = event
        for touch in began.sorted(by: { $0.timestamp < $1.timestamp }) {
            let point = touch.location(in: self)
            if let key = layout.index(at: point), layout.keys[key].kind == .globe {
                listTouch = touch
                listAnchor.frame = layout.keys[key].frame
            }
            handle { touches.began(id(touch), at: point, time: touch.timestamp) }
        }
        passToList(began, event)
    }

    override func touchesMoved(_ moved: Set<UITouch>, with event: UIEvent?) {
        latestEvent = event
        for touch in moved { handle { touches.moved(id(touch), to: touch.location(in: self), time: touch.timestamp) } }
        passToList(moved, event)
    }

    override func touchesEnded(_ ended: Set<UITouch>, with event: UIEvent?) {
        for touch in ended.sorted(by: { $0.timestamp < $1.timestamp }) {
            handle { touches.ended(id(touch), at: touch.location(in: self), time: touch.timestamp) }
        }
        passToList(ended, event)
        if let listTouch, ended.contains(listTouch) { self.listTouch = nil }
        latestEvent = nil
    }

    override func touchesCancelled(_ cancelled: Set<UITouch>, with event: UIEvent?) {
        for touch in cancelled { handle { touches.cancelled(id(touch)) } }
        passToList(cancelled, event)
        if let listTouch, cancelled.contains(listTouch) { self.listTouch = nil }
        latestEvent = nil
    }

    private func id(_ touch: UITouch) -> Int { ObjectIdentifier(touch).hashValue }

    /// One change by a finger or the clock, and what it means for the picture and the timer.
    private func handle(_ change: () -> Void) {
        let layerBefore = touches.layout.layer, shiftBefore = (touches.isShifted, touches.isCapsLocked)
        change()
        if touches.layout.layer != layerBefore || (touches.isShifted, touches.isCapsLocked) != shiftBefore {
            refresh()
        } else {
            drawLook()
        }
        // A timer that rings too early does no harm: the next one is set after it.
        guard let deadline = touches.nextDeadline else { return stopTimer() }
        if timer == nil || deadline < timerRings { startTimer(for: deadline) }
    }

    private func stopTimer() {
        timer?.invalidate()
        timer = nil
    }

    private func startTimer(for deadline: TimeInterval) {
        stopTimer()
        timerRings = deadline
        let delay = max(0, deadline - ProcessInfo.processInfo.systemUptime)
        let timer = Timer(timeInterval: delay, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.timer = nil
                self.handle { self.touches.tick(ProcessInfo.processInfo.systemUptime + 0.001) }
            }
        }
        // Fingers on the keys keep the run loop in its tracking mode.
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    private func send(_ event: KeyEvent) { onEvent?(event) }

    private func passToList(_ changed: Set<UITouch>, _ event: UIEvent?) {
        guard let listTouch, changed.contains(listTouch), let event else { return }
        onGlobe?(listAnchor, event)
    }

    private func openKeyboardList() {
        guard let event = latestEvent, let key = layout.index(of: .resize(.compact)) else { return }
        listAnchor.frame = layout.keys[key].frame
        listTouch = event.allTouches?.first { layout.keys[key].touchArea.contains($0.location(in: self)) }
        onGlobe?(listAnchor, event)
    }

    // MARK: Accessibility

    @objc private func updateSwiping() { touches.allowsSwiping = allowsSwiping && !UIAccessibility.isVoiceOverRunning }

    private var elements: [KeyElement]?

    override var isAccessibilityElement: Bool { get { false } set {} }
    override var accessibilityElements: [Any]? {
        get {
            if let elements { return elements }
            let made = layout.keys.map { KeyElement($0, on: self) }
            elements = made
            return made
        }
        set {}
    }

    /// A key chosen without a finger on it: VoiceOver, Voice Control, Switch Control, a keyboard.
    func press(_ kind: KeyKind) {
        guard let index = layout.index(of: kind) else { return }
        let area = layout.keys[index].frame, point = CGPoint(x: area.midX, y: area.midY)
        let now = ProcessInfo.processInfo.systemUptime
        handle {
            touches.began(-1, at: point, time: now)
            touches.ended(-1, at: point, time: now)
        }
        if kind == .shift || layout.index(of: kind) != index {
            UIAccessibility.post(notification: .layoutChanged, argument: nil)
        }
    }
}
