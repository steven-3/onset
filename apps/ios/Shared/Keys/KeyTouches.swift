import CoreGraphics
import Foundation

/// What fingers on the keys mean. No drawing and no text: it takes touches and the time, says
/// what was typed, and keeps what the surface should show.
///
/// A letter is typed when its finger lifts. A second finger types the first one’s letter at once,
/// so two thumbs may overlap. A finger that leaves its key becomes a swipe.
final class KeyTouches {
    private(set) var layout: KeyLayout {
        didSet { if layout.keys.map(\.kind) != oldValue.keys.map(\.kind) { letGo() } }
    }
    private(set) var look = KeyLook()
    /// The path of the swipe going on, in keys. Stays after the lift until the next one starts.
    private(set) var path: [SwipePoint] = []

    var place: KeyLayout.Place { didSet { if place != oldValue { layout = KeyLayout(layout.layer, in: place) } } }
    var isShifted = false
    var isCapsLocked = false
    var allowsSwiping = true
    /// Chances of the next letter, 0 for a, or empty.
    var nextLetters: [Float] = []

    var onEvent: ((KeyEvent) -> Void)?
    /// Something to hear and to feel: a key went down, or what is held went on.
    var onPress: ((KeyPress) -> Void)?
    /// The emoji key was held: the list of keyboards should open.
    var onKeyboardList: (() -> Void)?

    private enum Role {
        case character(LetterTouch?)
        case options
        case swipe(lastGuess: TimeInterval)
        case space, cursor(CGPoint)
        case delete(since: TimeInterval)
        /// Turns off when lifted: it was on before, or a letter was typed while it was held.
        case shift(turnsOff: Bool)
        /// 123 went down and showed its layer; a slide types one symbol and goes back.
        case layer(back: KeyLayer)
        /// Acts when lifted: return, Compact, ABC.
        case plain
        /// Already typed, or slid away. Waits for the lift.
        case spent
    }

    private struct Touch {
        let id: Int
        var key: Int
        let start: CGPoint
        var role: Role
        var deadline: TimeInterval?
    }

    private var touches: [Touch] = []
    private var lastShiftTap = -TimeInterval.infinity
    /// Nothing was typed since, so another tap on shift locks it.
    private var mayLock = false
    /// A character was typed on the numbers since they were shown, so space goes back to letters.
    private var typedOnNumbers = false

    init(_ layer: KeyLayer, in place: KeyLayout.Place) {
        self.place = place
        layout = KeyLayout(layer, in: place)
        path.reserveCapacity(KeyTiming.longestPath)
    }

    func show(_ layer: KeyLayer) {
        guard layer != layout.layer else { return }
        layout = KeyLayout(layer, in: place)
        typedOnNumbers = false
    }

    /// Takes over shift and the odds of the next letter after every change to the text. While shift
    /// is held, the finger decides.
    func follow(_ typing: some Typing) {
        nextLetters = typing.nextLetters
        guard !touches.contains(where: { if case .shift = $0.role { true } else { false } }) else { return }
        isShifted = typing.isShifted
        isCapsLocked = typing.isCapsLocked
    }

    /// Other keys stand under the fingers now, so what they held means nothing any more. Only a
    /// held shift still does.
    private func letGo() {
        look = KeyLook()
        for index in touches.indices {
            touches[index].deadline = nil
            switch touches[index].role {
            case .shift: break
            case .swipe:
                touches[index].role = .spent
                dropSwipe()
            default: touches[index].role = .spent
            }
        }
    }

    /// When `tick` wants to be called next.
    var nextDeadline: TimeInterval? { touches.compactMap(\.deadline).min() }

    // MARK: Fingers

    func began(_ id: Int, at point: CGPoint, time: TimeInterval) {
        guard layout.index(at: point) != nil else { return }
        // What the first finger typed may have changed the layer, so ask for the key after it.
        for index in touches.indices { finishEarly(index) }
        guard let key = layout.index(at: point) else { return }

        var touch = Touch(id: id, key: key, start: point, role: .plain)
        look.pressed.insert(key)
        onPress?(layout.keys[key].kind.press)
        switch layout.keys[key].kind {
        case .character:
            let letter = letterTouch(at: point, key: key)
            if let letter, let better = layout.index(of: .character(Letters.character(letter.letter))), better != key {
                look.pressed.remove(key)
                look.pressed.insert(better)
                touch.key = better
            }
            touch.role = .character(letter)
            touch.deadline = time + KeyTiming.optionsAfter
            look.popover = touch.key
        case .space:
            touch.role = .space
            touch.deadline = time + KeyTiming.cursorAfter
        case .delete:
            touch.role = .delete(since: time)
            touch.deadline = time + KeyTiming.repeatAfter
            onEvent?(.deleteCharacter)
        case .shift:
            pressShift(&touch, time: time)
        case .layer(let layer):
            pressLayer(layer, touch: &touch, at: point)
        case .emoji:
            touch.deadline = time + KeyTiming.listAfter
        case .resize, .returnKey, .globe:
            break
        }
        touches.append(touch)
    }

    /// `isLatest` is false for a place the finger has already left again. It counts for the path of a
    /// swipe, and is not worth a guess of its own.
    func moved(_ id: Int, to point: CGPoint, time: TimeInterval, isLatest: Bool = true) {
        guard let index = touches.firstIndex(where: { $0.id == id }) else { return }
        switch touches[index].role {
        case .character(let letter):
            let start = touches[index].start
            guard hypot(point.x - start.x, point.y - start.y) > KeyTiming.swipeStart else { return }
            if letter != nil, allowsSwiping, touches.count == 1 {
                startSwipe(index, to: point, time: time)
            } else {
                slide(index, to: point, time: time)
            }
        case .swipe(let lastGuess):
            add(point, time: time)
            if isLatest, time - lastGuess >= KeyTiming.guessEvery {
                touches[index].role = .swipe(lastGuess: time)
                onEvent?(.swipe(path, isFinal: false))
            }
        case .options:
            let chosen = look.options?.chosen
            look.options?.choose(at: point)
            if look.options?.chosen != chosen { onPress?(.accent) }
        case .cursor(var from):
            let steps = Int((point.x - from.x) / KeyTiming.pointsPerCharacter)
            let lines = Int((point.y - from.y) / KeyTiming.pointsPerLine)
            from.x += CGFloat(steps) * KeyTiming.pointsPerCharacter
            from.y += CGFloat(lines) * KeyTiming.pointsPerLine
            touches[index].role = .cursor(from)
            if lines != 0 { onEvent?(.moveLines(lines)) }
            if steps != 0 { onEvent?(.moveCursor(by: steps)) }
        case .delete, .plain, .space:
            guard isFar(point, from: touches[index].key) else { return }
            release(index)
            touches[index].role = .spent
            touches[index].deadline = nil
        case .layer:
            slide(index, to: point, time: time)
        case .shift, .spent:
            break
        }
    }

    func ended(_ id: Int, at point: CGPoint, time: TimeInterval) {
        guard let index = touches.firstIndex(where: { $0.id == id }) else { return }
        let touch = touches[index]
        release(index)
        touches.remove(at: index)

        switch touch.role {
        case .swipe:
            add(point, time: time)
            finishSwipe(from: touch)
        case .shift(let turnsOff):
            guard turnsOff, !isCapsLocked else { break }
            // Held, not tapped: a letter another finger still holds belongs to it.
            if time - lastShiftTap >= KeyTiming.heldShift {
                for index in touches.indices {
                    if case .character = touches[index].role { finishEarly(index) }
                }
            }
            setShift(false)
        case .layer(let back):
            if case .character = layout.keys[touch.key].kind {
                type(touch.key, letter: nil)
                change(to: back)
            }
        default:
            act(touch)
        }
    }

    func cancelled(_ id: Int) {
        guard let index = touches.firstIndex(where: { $0.id == id }) else { return }
        let role = touches[index].role
        release(index)
        touches.remove(at: index)
        switch role {
        case .swipe: dropSwipe()
        case .options: look.options = nil
        case .shift(turnsOff: true) where !isCapsLocked: setShift(false)
        default: break
        }
    }

    /// Something held long enough.
    func tick(_ time: TimeInterval) {
        for index in touches.indices {
            guard let deadline = touches[index].deadline, deadline <= time else { continue }
            touches[index].deadline = nil
            switch touches[index].role {
            case .character:
                let key = layout.keys[touches[index].key]
                guard let options = KeyOptions(for: key, uppercase: isShifted || isCapsLocked, in: layout) else { continue }
                touches[index].role = .options
                look.popover = nil
                look.options = options
                onPress?(.accent)
            case .space:
                touches[index].role = .cursor(touches[index].start)
                look.pressed.remove(touches[index].key)
                look.isMovingCursor = true
                onPress?(.cursor)
            case .delete(let since):
                let isWords = time - since >= KeyTiming.wordsAfter
                onPress?(isWords ? .deleteWords : .deleteAgain)
                onEvent?(isWords ? .deleteWord : .deleteCharacter)
                if isWords { onEvent?(.deleteWord) }
                // From when it was due, or each late timer would slow the rest down.
                let every = isWords ? KeyTiming.wordsEvery : KeyTiming.repeatEvery
                touches[index].deadline = max(deadline + every, time + every / 2)
            case .plain:
                release(index)
                touches[index].role = .spent
                onKeyboardList?()
            default:
                break
            }
        }
    }

    // MARK: Letters

    /// A letter may reach a little into its neighbour when it is far likelier to come next.
    private func letterTouch(at point: CGPoint, key: Int) -> LetterTouch? {
        guard layout.layer == .letters, layout.keys[key].kind.letter != nil else { return nil }
        return LetterTouch(at: layout.tapPoint(point), odds: isCapsLocked ? [] : nextLetters)
    }

    private func type(_ key: Int, letter: LetterTouch?) {
        guard case .character(let text) = layout.keys[key].kind else { return }
        let isLetter = layout.keys[key].kind.letter != nil
        let isCapital = isLetter && (isShifted || isCapsLocked)
        onEvent?(.character(isCapital ? text.uppercased() : text, candidates: letter?.candidates ?? [:]))
        afterCharacter(text)
    }

    private func afterCharacter(_ text: String) {
        mayLock = false
        if layout.layer == .numbers || layout.layer == .symbols {
            typedOnNumbers = true
            // it’s: the apostrophe is the one mark in the middle of a word.
            if text == "’" { change(to: .letters) }
        } else if layout.layer == .letters {
            markShiftUsed()
        }
    }

    /// One capital, unless shift is locked or still held.
    private func markShiftUsed() {
        guard !isCapsLocked else { return }
        for index in touches.indices {
            if case .shift = touches[index].role {
                touches[index].role = .shift(turnsOff: true)
                return
            }
        }
        isShifted = false
    }

    // MARK: Swiping

    private func startSwipe(_ index: Int, to point: CGPoint, time: TimeInterval) {
        path.removeAll(keepingCapacity: true)
        add(touches[index].start, time: time - 0.03)
        add(point, time: time)
        touches[index].role = .swipe(lastGuess: time)
        touches[index].deadline = nil
        look.pressed.remove(touches[index].key)
        look.popover = nil
        look.isSwiping = true
    }

    private func add(_ point: CGPoint, time: TimeInterval) {
        guard path.count < KeyTiming.longestPath else { return }
        let place = layout.gridPoint(point)
        path.append(SwipePoint(x: place.x, y: place.y, time: time))
    }

    private func dropSwipe() {
        path.removeAll(keepingCapacity: true)
        onEvent?(.swipe([], isFinal: true))
    }

    private func finishSwipe(from touch: Touch) {
        guard let first = path.first else { return }
        let reach = path.reduce(CGFloat(0)) { max($0, hypot($1.x - first.x, $1.y - first.y)) }
        // A tap that slipped, not a word.
        if reach < 0.75, case .character = layout.keys[touch.key].kind {
            onEvent?(.swipe([], isFinal: true))
            type(touch.key, letter: letterTouch(at: touch.start, key: touch.key))
            return
        }
        onEvent?(.swipe(path, isFinal: true))
        markShiftUsed()
    }

    // MARK: Other keys

    private func pressShift(_ touch: inout Touch, time: TimeInterval) {
        touch.role = .shift(turnsOff: false)
        if isCapsLocked {
            setShift(false)
        } else if mayLock, time - lastShiftTap < KeyTiming.doubleTap {
            setShift(true, locked: true)
        } else if isShifted {
            // Held at the start of a sentence it still makes capitals.
            touch.role = .shift(turnsOff: true)
        } else {
            setShift(true)
        }
        lastShiftTap = time
        mayLock = true
    }

    private func setShift(_ isOn: Bool, locked: Bool = false) {
        isShifted = isOn
        isCapsLocked = locked
        onEvent?(.shift(isOn: isOn, isLocked: locked))
    }

    private func pressLayer(_ layer: KeyLayer, touch: inout Touch, at point: CGPoint) {
        let back = layout.layer
        guard back != .compact else {
            // The keyboard grows first; the surface is told when it has.
            onEvent?(.show(layer))
            touch.role = .spent
            look.pressed.remove(touch.key)
            return
        }
        look.pressed.remove(touch.key)
        change(to: layer)
        touch.role = .layer(back: back)
        touch.key = layout.index(at: point) ?? touch.key
        look.pressed.insert(touch.key)
    }

    private func change(to layer: KeyLayer) {
        show(layer)
        onEvent?(.show(layer))
    }

    /// Without swipe typing a finger takes its press along.
    private func slide(_ index: Int, to point: CGPoint, time: TimeInterval) {
        guard let key = layout.index(at: point), key != touches[index].key else { return }
        let isCharacter = if case .character = layout.keys[key].kind { true } else { false }
        if case .character = touches[index].role {
            guard isCharacter else { return }
            touches[index].role = .character(letterTouch(at: point, key: key))
            touches[index].deadline = time + KeyTiming.optionsAfter
        }
        look.pressed.remove(touches[index].key)
        touches[index].key = key
        look.pressed.insert(key)
        look.popover = isCharacter ? key : nil
    }

    private func isFar(_ point: CGPoint, from key: Int) -> Bool {
        !layout.keys[key].touchArea.insetBy(dx: -KeyTiming.slack, dy: -KeyTiming.slack).contains(point)
    }

    /// A key does what it does when its finger lifts.
    private func act(_ touch: Touch) {
        switch touch.role {
        case .character(let letter):
            type(touch.key, letter: letter)
        case .options:
            guard let options = look.options else { return }
            look.options = nil
            let text = options.items[options.chosen]
            onEvent?(.character(text, candidates: [:]))
            afterCharacter(text)
        case .space:
            onEvent?(.space)
            if typedOnNumbers { change(to: .letters) }
        case .plain:
            switch layout.keys[touch.key].kind {
            case .returnKey:
                onEvent?(.returnKey)
                if typedOnNumbers { change(to: .letters) }
            case .resize(let size): onEvent?(.resize(size))
            case .emoji: onEvent?(.emoji)
            default: break
            }
        default:
            break
        }
    }

    /// A second finger came down: what the first one holds is typed now, in the right order.
    private func finishEarly(_ index: Int) {
        let touch = touches[index]
        switch touch.role {
        case .character, .options, .space, .swipe, .delete: break
        case .plain where layout.keys[touch.key].kind == .returnKey: break
        default: return
        }
        release(index)
        touches[index].role = .spent
        touches[index].deadline = nil
        if case .swipe = touch.role { finishSwipe(from: touch) } else { act(touch) }
    }

    private func release(_ index: Int) {
        let touch = touches[index]
        // Another finger may hold that key by now.
        if case .spent = touch.role { return }
        look.pressed.remove(touch.key)
        if look.popover == touch.key { look.popover = nil }
        switch touch.role {
        case .swipe: look.isSwiping = false
        case .cursor: look.isMovingCursor = false
        case .character, .options, .space, .delete, .shift, .layer, .plain, .spent: break
        }
    }
}
