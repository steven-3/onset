import CoreGraphics
import Foundation
@testable import Onset
import OnsetText

/// A text field with the engine typing into it.
final class Desk {
    let engine: TypingEngine
    var before: String
    var after = ""

    static let data: TypingData = {
        let folder = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../../Keyboard/Keys").standardized
        return try! TypingData(folder: folder)
    }()

    init(_ text: String = "", vocabulary: [String] = [], spelling: Spelling? = nil, rules: FieldRules = FieldRules()) {
        engine = TypingEngine(vocabulary: vocabulary.map { Term(id: $0, term: $0, heardAs: []) }, spelling: spelling, data: Self.data)
        engine.rules = rules
        before = text
        engine.contextChanged(before: text, after: "")
    }

    func apply(_ edit: TextEdit) { before = String(before.dropLast(edit.delete)) + edit.insert }
    func send(_ event: KeyEvent) {
        if !before.isEmpty { engine.fieldShowsText = true }
        apply(engine.edit(for: event, before: before, after: after))
    }

    /// Types with a finger in the middle of each key, the capitals from the engine’s own shift.
    func type(_ text: String) {
        for character in text {
            switch character {
            case " ": send(.space)
            case "\n": send(.returnKey)
            case "⌫": send(.deleteCharacter)
            default:
                let key = String(character)
                if let letter = Letters.of(key)?.first, character.isLetter {
                    let touch = LetterTouch(at: KeyGrid.centre(of: letter))
                    let isCapital = character.isUppercase || engine.isShifted
                    send(.character(isCapital ? key.uppercased() : key, candidates: touch.candidates))
                } else {
                    send(.character(key, candidates: [:]))
                }
            }
        }
    }

    /// Taps at these places, in keys, as a real finger that misses.
    func tap(_ letter: String, leaningTo other: String, by share: CGFloat = 0.45) {
        let a = KeyGrid.centre(of: Letters.of(letter)![0]), b = KeyGrid.centre(of: Letters.of(other)![0])
        let touch = LetterTouch(at: CGPoint(x: a.x + (b.x - a.x) * share, y: a.y + (b.y - a.y) * share))
        send(.character(letter, candidates: touch.candidates))
    }

    func swipe(_ word: String, isFinal: Bool = true) { send(.swipe(Self.path(word), isFinal: isFinal)) }
    func choose(_ text: String) {
        guard let suggestion = engine.suggestions.first(where: { $0.text == text }) else { return }
        apply(engine.edit(choosing: suggestion, before: before))
    }
    var offered: [String] { engine.suggestions.map(\.text) }

    /// A clean swipe at a calm speed, slower at the corners.
    static func path(_ word: String) -> [SwipePoint] {
        let stops = Letters.of(word)!.map { KeyGrid.centre(of: $0) }
        var path = [SwipePoint(x: stops[0].x, y: stops[0].y, time: 0)]
        for (from, to) in zip(stops, stops.dropFirst()) where from != to {
            let steps = max(5, Int(hypot(to.x - from.x, to.y - from.y) * 4))
            for step in 1...steps {
                let part = (1 - cos(CGFloat(step) / CGFloat(steps) * .pi)) / 2
                path.append(SwipePoint(x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part,
                                       time: path.last!.time + 0.016))
            }
        }
        return path
    }
}

/// The keys and the engine together, with thumbs that land where they are told to.
final class Typist {
    let desk: Desk
    let touches: KeyTouches
    private var time = 0.0, finger = 0
    var text: String { desk.before }

    init(vocabulary: [String] = [], capitals: FieldRules.Capitals = .none) {
        desk = Desk(vocabulary: vocabulary, rules: FieldRules(capitals: capitals))
        let height = BarMetrics(size: .full).keyboardHeight(isTall: false)
        touches = KeyTouches(.letters, in: .init(size: CGSize(width: 402, height: height)))
        touches.onEvent = { [desk, unowned touches] event in
            if case .show = event { return }
            desk.send(event)
            touches.follow(desk.engine)
        }
        clear()
    }

    func clear() {
        desk.before = ""
        // The first text tells the engine that this field shows what is in it.
        desk.engine.contextChanged(before: "So", after: "")
        desk.engine.contextChanged(before: "", after: "")
        touches.show(.letters)
        touches.follow(desk.engine)
    }

    func middle(of key: Character) -> CGPoint {
        let kind: KeyKind = switch key {
        case " ": .space
        case "\n": .returnKey
        case "⌫": .delete
        default: .character(String(key))
        }
        // From the letters, also when 123 was hit by mistake.
        let layout = KeyLayout(.letters, in: touches.place), frame = layout.keys[layout.index(of: kind)!].frame
        return CGPoint(x: frame.midX, y: frame.midY)
    }

    func tap(_ key: Character, missing: CGPoint = .zero) {
        let middle = middle(of: key), point = CGPoint(x: middle.x + missing.x, y: middle.y + missing.y)
        (finger, time) = (finger + 1, time + 0.6)
        // iOS gives a keyboard nothing of a finger below its view, where Apple’s own still types.
        guard point.y < touches.place.size.height else { return }
        touches.began(finger, at: point, time: time)
        touches.ended(finger, at: point, time: time + 0.05)
    }

    func type(_ text: String) { for key in text { tap(key) } }
}

/// What a phone would know, for the tests.
final class PhoneWords: Spelling {
    var known: Set<String> = []
    var names: [String] = []
    var replacements: [String: String] = [:]
    func knows(_ word: String) -> Bool { known.contains(word.lowercased()) }
    var guesses: [String: [String]] = [:]
    func guesses(for word: String) -> [String] { guesses[word] ?? [] }
}
