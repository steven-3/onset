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
    var isShifted: Bool { touches.isShifted }
    var isCapsLocked: Bool { touches.isCapsLocked }
    var returnKey = ReturnKey() { didSet { if returnKey != oldValue { refresh() } } }
    var showsGlobe = false { didSet { if showsGlobe != oldValue { setNeedsLayout() } } }
    var field = FieldKind.text { didSet { if field != oldValue { setNeedsLayout() } } }
    /// Off in the setting "Swipe to type", and always while VoiceOver runs.
    var allowsSwiping = true { didSet { updateSwiping() } }

    var onEvent: ((KeyEvent) -> Void)?
    /// To hear and to feel.
    var onPress: ((KeyPress) -> Void)?
    /// The emoji key was held: `handleInputModeList(from:with:)` opens the list of keyboards.
    var onKeyboardList: ((UIView, UIEvent) -> Void)?
    /// The globe, chosen without a finger on it.
    var onNextKeyboard: (() -> Void)?
    /// Lies over the globe key and draws nothing. iOS reads the touch of a real button to tell a tap,
    /// which goes to the next keyboard, from a hold, which opens the list.
    let globe = UIButton()

    private let touches: KeyTouches
    private let plates = KeyPlates()
    private let popover = KeyPopover()
    private let trail = SwipeTrail()
    /// Where the list of keyboards comes out of the emoji key. It draws nothing.
    private let listAnchor = UIView()
    private var latestEvent: UIEvent?
    private var timer: Timer?
    private var timerRings: TimeInterval = 0
    private var drawn = KeyLook()
    private var drawnLayout: KeyLayout?
    /// The key of a popover whose finger is gone. It is still on show for a moment.
    private var leaving: Int?
    private var farewell: Timer?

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
        addSubview(globe)
        layer.addSublayer(popover.layer)

        touches.onEvent = { [weak self] event in self?.send(event) }
        touches.onPress = { [weak self] in self?.onPress?($0) }
        touches.onKeyboardList = { [weak self] in self?.openKeyboardList() }
        globe.addAction(UIAction { [weak self] _ in self?.pressGlobe() }, for: .touchDown)
        globe.addAction(UIAction { [weak self] _ in self?.liftGlobe() },
                        for: [.touchUpInside, .touchUpOutside, .touchCancel])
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
        let before = (isShifted, isCapsLocked)
        touches.follow(typing)
        if before != (isShifted, isCapsLocked) { refresh() }
    }

    var layout: KeyLayout { touches.layout }
    /// How the user’s thumbs miss. The controller keeps it.
    var thumbs: ThumbMiss {
        get { touches.thumbs }
        set { touches.thumbs = newValue }
    }

    // MARK: Drawing

    override func layoutSubviews() {
        super.layoutSubviews()
        touches.place = KeyLayout.Place(
            size: bounds.size, sideInset: max(safeAreaInsets.left, safeAreaInsets.right),
            isLandscape: traitCollection.verticalSizeClass == .compact, isPad: traitCollection.userInterfaceIdiom == .pad,
            showsGlobe: showsGlobe, field: field, scale: max(1, traitCollection.displayScale))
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
            KeyFace($0, layer: layout.layer, isShifted: isShifted, isCapsLocked: isCapsLocked, returnKey: returnKey,
                    isLandscape: touches.place.isLandscape)
        }
        if layout != drawnLayout {
            // Other keys, or the same ones somewhere else.
            dropPopover()
            drawn.popover = nil
            drawnLayout = layout
        }
        plates.show(layout, faces: faces, pressed: pressed, style: style)
        trail.color = Tokens.Colors.muted.uiColor.resolvedColor(with: traitCollection)
        let globeKey = layout.index(of: .globe).map { layout.keys[$0] }
        globe.isHidden = globeKey == nil
        globe.frame = globeKey?.touchArea ?? .zero
        drawLook(again: true)
        elements = nil
    }

    /// Draws only what a touch changed. `again` when the keys below it did.
    private func drawLook(again: Bool = false) {
        let look = touches.look
        if touches.look.isSwiping { trail.show(touches.path, in: layout) } else if drawn.isSwiping { trail.vanish() }
        guard again || look != drawn else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if let options = look.options {
            dropPopover()
            popover.show(options, style: style)
        } else if let key = look.popover, layout.keys.indices.contains(key), style.hasPopovers {
            dropPopover()
            let face = KeyFace(layout.keys[key], layer: layout.layer, isShifted: isShifted, isCapsLocked: isCapsLocked,
                               isLandscape: touches.place.isLandscape)
            popover.show(face, over: layout.keys[key], in: layout, style: style)
        } else if let key = drawn.popover, style.hasPopovers, !look.isSwiping {
            leavePopover(key)
        } else if leaving == nil || look.isSwiping {
            dropPopover()
        }
        plates.setPressed(pressed)
        CATransaction.commit()
        if look.isMovingCursor != drawn.isMovingCursor { plates.setFaded(look.isMovingCursor) }
        drawn = look
    }

    private var pressed: Set<Int> { touches.look.pressed.union(leaving.map { [$0] } ?? []) }

    /// A fast finger is gone after 30 ms, and nobody would have seen its letter.
    private func leavePopover(_ key: Int) {
        leaving = key
        farewell?.invalidate()
        let timer = Timer(timeInterval: KeyTiming.popoverStays, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                self.dropPopover()
                self.plates.setPressed(self.pressed)
                CATransaction.commit()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        farewell = timer
    }

    private func dropPopover() {
        farewell?.invalidate()
        (farewell, leaving) = (nil, nil)
        popover.hide()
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
            handle { touches.began(id(touch), at: point, time: touch.timestamp) }
        }
    }

    override func touchesMoved(_ moved: Set<UITouch>, with event: UIEvent?) {
        latestEvent = event
        for touch in moved { handle { follow(touch, with: event) } }
    }

    /// iOS reports a finger once per frame, or later when it is busy, with every place it was since.
    private func follow(_ touch: UITouch, with event: UIEvent?) {
        let places = event?.coalescedTouches(for: touch) ?? [touch]
        for (index, place) in places.enumerated() {
            touches.moved(id(touch), to: place.location(in: self), time: place.timestamp,
                          isLatest: index == places.count - 1)
        }
    }

    override func touchesEnded(_ ended: Set<UITouch>, with event: UIEvent?) {
        for touch in ended.sorted(by: { $0.timestamp < $1.timestamp }) {
            handle {
                for place in (event?.coalescedTouches(for: touch) ?? []).dropLast() {
                    touches.moved(id(touch), to: place.location(in: self), time: place.timestamp, isLatest: false)
                }
                touches.ended(id(touch), at: touch.location(in: self), time: touch.timestamp)
            }
        }
        keep(event)
    }

    override func touchesCancelled(_ cancelled: Set<UITouch>, with event: UIEvent?) {
        for touch in cancelled { handle { touches.cancelled(id(touch)) } }
        keep(event)
    }

    /// The list of keyboards opens from the event of a finger that is still down.
    private func keep(_ event: UIEvent?) {
        let isDown = event?.allTouches?.contains { $0.phase != .ended && $0.phase != .cancelled } == true
        latestEvent = isDown ? event : nil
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

    private func openKeyboardList() {
        guard let event = latestEvent, let key = layout.index(of: .emoji) else { return }
        listAnchor.frame = layout.keys[key].frame
        onKeyboardList?(listAnchor, event)
    }

    /// The button has the touch, the key below it still looks and sounds pressed.
    private func pressGlobe() {
        let middle = CGPoint(x: globe.frame.midX, y: globe.frame.midY)
        handle { touches.began(Self.globeFinger, at: middle, time: ProcessInfo.processInfo.systemUptime) }
    }

    private func liftGlobe() { handle { touches.cancelled(Self.globeFinger) } }

    private static let globeFinger = -2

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
        if kind == .globe { onNextKeyboard?() }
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
