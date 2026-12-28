import AppKit
import SwiftUI

extension Buddy {
    /// What the body does on top of a pose, for one frame. Lengths are parts of Buddy's width.
    struct Act {
        var shift = CGPoint.zero
        /// 1 is at rest. Less is squashed and wider, more is stretched and thinner. The feet stay down.
        var stretch: CGFloat = 1
        var roll: CGFloat = 0
        var look = CGPoint.zero
        var blink: CGFloat = 0
        /// How wide the eyes smile.
        var glee: CGFloat = 0
        var mouth: CGFloat = 0
        /// Seconds since drops flew off, and nil while none do.
        var splash: Double?
        /// How far a drop has run down, from 0 to 1.
        var drip: CGFloat?
    }

    /// What the user did to him, and what he does by himself. Every picture follows from the time alone.
    struct Life {
        private(set) var poked: Double?
        private var pokes = 0
        private(set) var pull = CGVector.zero
        private var letGo: Double?
        private(set) var held = false
        private var look = CGPoint.zero
        private var pointer = CGPoint.zero
        private var pointed = -Double.infinity

        static let lively = 12.0
        /// He repeats the gesture of his pose this often.
        static let round = 6.0
        private static let gesture = 1.3
        private static let settle = 1.2

        /// Three quick pokes make him turn over.
        private var flips: Bool { pokes > 0 && pokes % 3 == 0 }

        mutating func poke(at time: Double) {
            pokes = poked.map { time - $0 < 0.7 } == true ? pokes + 1 : 1
            poked = time
        }

        mutating func drag(by distance: CGVector) {
            held = true
            letGo = nil
            // It gets harder the further he is pulled.
            func give(_ value: CGFloat) -> CGFloat { 0.6 * value / (0.6 + abs(value)) }
            pull = CGVector(dx: give(distance.dx), dy: give(distance.dy))
        }

        mutating func release(at time: Double) {
            held = false
            letGo = time
        }

        /// The eyes go after a pointer that moves, and back a while after it has stopped.
        mutating func watch(_ place: CGPoint, from center: CGPoint, at time: Double) {
            if abs(place.x - pointer.x) + abs(place.y - pointer.y) > 1 { pointed = time }
            pointer = place
            let x = place.x - center.x, y = place.y - center.y
            let far = max(1, hypot(x, y)), reach = min(1, far / 120) * 0.085
            let end = time - pointed < 1.5 ? CGPoint(x: x / far * reach, y: y / far * reach) : .zero
            look.x += (end.x - look.x) * 0.22
            look.y += (end.y - look.y) * 0.22
        }

        /// How long the next picture can wait. After a while he only moves for a gesture, so a card that stays costs little.
        func wait(_ pose: Buddy, age: Double, at time: Double) -> Double {
            let frame = Double(DesignTokens.DurationMs.buddyFrame) / 1000
            let busy = held || letGo.map { time - $0 < Self.settle } == true || poked.map { time - $0 < Self.settle } == true
            let beat = age.truncatingRemainder(dividingBy: Self.round)
            if busy || beat < Self.gesture { return frame / 2 }
            if pose.working || age < Self.lively || time - pointed < 2 { return frame }
            return max(frame, Self.round - beat)
        }

        func act(_ pose: Buddy, age: Double, at time: Double, voice: CGFloat = 0) -> Act {
            var act = Act()
            let beat = age.truncatingRemainder(dividingBy: Self.round), first = age < Self.round
            let awake = CGFloat(min(1, max(0, Self.lively - age)))
            let breath = sin(age * 2 * .pi / (pose == .sleeping ? 4 : 2.6))
            act.stretch += (pose == .sleeping ? 0.045 : 0.02) * breath * awake
            act.look = look
            // Two blinks in each round, the second one after a pause.
            for moment in [2.1, 4.7] where pose != .sleeping && awake > 0 {
                act.blink = max(act.blink, CGFloat(max(0, 1 - abs(beat - moment) / 0.09)))
            }
            switch pose {
            case .done:
                Self.hop(&act, beat, height: first ? 0.24 : 0.1)
                act.glee = 1
                if first, beat > 0.42 { act.splash = beat - 0.42 }
                act.roll += 0.05 * sin(age * 2.4) * awake
            case .waiting:
                // He leans over to the words, twice.
                act.roll = -0.2 * CGFloat(sin(beat * 2 * .pi / 0.65) * Self.fade(beat))
                act.shift.y = 0.07 * CGFloat(abs(sin(beat * 2 * .pi / 0.65)) * Self.fade(beat))
                act.look.x += 0.06 * CGFloat(Self.fade(beat))
            case .reminder:
                act.roll = 0.26 * CGFloat(sin(beat * 2 * .pi / 0.42) * exp(-2.6 * beat))
            case .failed:
                act.shift.x = 0.07 * CGFloat(sin(beat * 2 * .pi / 0.13) * exp(-5 * beat))
                act.stretch -= 0.06 * CGFloat(Self.fade(beat))
                if beat > 0.5, beat < Self.gesture { act.drip = CGFloat((beat - 0.5) / (Self.gesture - 0.5)) }
            case .answering:
                // Two rhythms that never quite meet look like words.
                act.mouth = CGFloat(max(0, 0.35 + 0.4 * sin(age * 17) + 0.3 * sin(age * 11.3)))
                act.shift.y = 0.025 * CGFloat(abs(sin(age * 5.6)))
                act.roll = 0.05 * CGFloat(sin(age * 2.8))
            case .listening:
                act.stretch += 0.07 * voice
                act.roll = 0.06 * CGFloat(sin(age * 1.9))
            case .thinking:
                act.roll = 0.14 * CGFloat(sin(age * 3.1))
            case .idle:
                act.roll = 0.09 * CGFloat(sin(beat * 2 * .pi / 1.3) * Self.fade(beat))
            case .sleeping: break
            }
            if let poked, time >= poked, time - poked < Self.settle {
                let t = time - poked
                act.stretch -= 0.34 * CGFloat(exp(-4.5 * t) * cos(15 * t))
                act.glee = max(act.glee, CGFloat(min(1, max(0, (Self.settle - t) * 4))))
                act.mouth = max(act.mouth, CGFloat(max(0, 1 - t / 0.7)))
                act.splash = t
                if flips {
                    let turn = min(1, t / 0.6), ease = turn * turn * (3 - 2 * turn)
                    act.roll -= CGFloat(ease * 2 * .pi)
                    act.shift.y += 0.2 * CGFloat(sin(turn * .pi))
                }
            }
            let spring = letGo.map { t -> CGFloat in
                let t = max(0, time - t)
                return t < Self.settle ? CGFloat(exp(-4 * t) * cos(17 * t)) : 0
            } ?? (held ? 1 : 0)
            act.stretch += pull.dy * spring * 0.9
            act.roll -= pull.dx * spring * 0.9
            act.shift.x += pull.dx * spring * 0.25
            if held { act.mouth = max(act.mouth, min(1, hypot(pull.dx, pull.dy) * 2)) }
            act.stretch = min(1.45, max(0.6, act.stretch))
            return act
        }

        private static func fade(_ beat: Double) -> Double { beat < gesture ? sin(beat / gesture * .pi) : 0 }

        /// Crouch, two hops of which the second is lower, and a squash at each landing.
        private static func hop(_ act: inout Act, _ beat: Double, height: CGFloat) {
            let starts = [(0.08, 0.34, 1.0), (0.5, 0.26, 0.5)]
            for (start, length, part) in starts {
                let t = (beat - start) / length
                if t > 0, t < 1 {
                    act.shift.y = 4 * CGFloat(t * (1 - t) * part) * height
                    act.stretch += 0.12 * CGFloat(abs(1 - 2 * t) * part)
                }
                let landed = beat - start - length
                if landed >= 0, landed < 0.5 { act.stretch -= height * CGFloat(part * exp(-9 * landed) * cos(20 * landed)) }
            }
            if beat < 0.08 { act.stretch -= height * CGFloat(beat / 0.08) * 0.8 }
        }
    }
}

extension Buddy.Shape {
    /// The pose with everything that he does on top of it.
    func draw(_ act: Buddy.Act, at center: CGPoint, width: CGFloat, in context: CGContext) {
        var shape = self
        shape.gaze.x += act.look.x
        shape.gaze.y += act.look.y
        if eyes > 0 {
            shape.eye.x += (0.13 - shape.eye.x) * act.glee
            shape.eye.y *= 1 - act.glee
            shape.bend += (0.15 - shape.bend) * act.glee
            shape.eyes += (min(shape.eyes, 0.52) - shape.eyes) * act.glee
            shape.eye.x += (0.12 - shape.eye.x) * act.blink
            shape.eye.y *= 1 - act.blink
            shape.bend *= 1 - act.blink
            shape.eyes += (min(shape.eyes, 0.42) - shape.eyes) * act.blink
        }
        shape.mouth = act.mouth
        let foot = CGPoint(x: center.x, y: center.y - width * height / 2)
        context.setFillColor(Ink.blood.cgColor)
        if let drip = act.drip {
            let size = width * 0.09 * (1 - 0.4 * drip)
            context.fillEllipse(in: CGRect(x: foot.x + width * 0.2 - size / 2, y: foot.y - width * 0.22 * drip * drip,
                                           width: size, height: size * 1.35))
        }
        if let time = act.splash, time < 0.7 {
            for index in 0..<7 {
                let way = Double(index) / 6 * 2 - 1, up = 1.15 - 0.45 * abs(way) + (index % 2 == 0 ? 0.2 : 0)
                let x = way * (0.42 + 0.3 * time), y = up * time - 2 * time * time
                let size = width * (index % 2 == 0 ? 0.12 : 0.085) * (1 - time / 0.7)
                context.fillEllipse(in: CGRect(x: foot.x + width * x - size / 2, y: foot.y + width * (0.08 + y) - size / 2,
                                               width: size, height: size))
            }
        }
        context.saveGState()
        // A turn all the way round goes about the middle, a lean about the feet.
        let pivot = abs(act.roll) > 0.8 ? 0 : -height / 2
        context.translateBy(x: center.x + act.shift.x * width, y: center.y + (act.shift.y + pivot) * width)
        context.rotate(by: act.roll)
        context.translateBy(x: 0, y: (-height / 2 - pivot) * width)
        context.scaleBy(x: 1 / act.stretch.squareRoot(), y: act.stretch)
        shape.draw(at: CGPoint(x: 0, y: height / 2 * width), width: width, in: context)
        context.restoreGState()
    }
}

/// Buddy on a page. He breathes, blinks, watches the pointer and can be poked and pulled while the window is in front.
struct BuddyPortrait: View {
    var size: CGFloat = Space.block
    @Environment(\.accessibilityReduceMotion) private var reduce
    @Environment(\.controlActiveState) private var active
    @State private var life = Buddy.Life()
    @State private var born = CACurrentMediaTime()
    @State private var pointer: CGPoint?

    var body: some View {
        let still = reduce || active != .key
        TimelineView(.animation(minimumInterval: Double(DesignTokens.DurationMs.buddyFrame) / 1000, paused: still)) { _ in
            let time = CACurrentMediaTime()
            // Room around him for a hop.
            Canvas { drawing, area in
                drawing.withCGContext { context in
                    context.translateBy(x: 0, y: area.height)
                    context.scaleBy(x: 1, y: -1)
                    let center = CGPoint(x: area.width / 2, y: area.height / 2)
                    // A page stays open for long, so he never settles as on a card.
                    let age = (time - born).truncatingRemainder(dividingBy: Buddy.Life.round)
                    var act = still ? Buddy.Act() : life.act(.idle, age: age, at: time)
                    if !still, let pointer {
                        act.look = CGPoint(x: min(1, max(-1, pointer.x / size - 0.5)) * 0.16,
                                           y: min(1, max(-1, 0.5 - pointer.y / size)) * 0.12)
                    }
                    Buddy.idle.shape().draw(act, at: center, width: size, in: context)
                }
            }
        }
        .frame(width: size * 2, height: size * 2).padding(-size / 2)
        .frame(width: size, height: size).contentShape(Rectangle())
        .onContinuousHover { phase in
            if case .active(let place) = phase { pointer = place } else { pointer = nil }
        }
        .gesture(DragGesture(minimumDistance: 0).onChanged { drag in
            guard !still else { return }
            if !life.held { life.poke(at: CACurrentMediaTime()) }
            life.drag(by: CGVector(dx: drag.translation.width / size, dy: -drag.translation.height / size))
        }.onEnded { _ in life.release(at: CACurrentMediaTime()) })
        .accessibilityHidden(true)
    }
}
