import Foundation

/// What a table hears and feels of one keyboard: each key is found by the moment its letter came,
/// and what lies around that moment is measured. Only the numbers leave this file.
nonisolated struct KeyMeasure: Sendable {
    enum Kind: String, CaseIterable, Sendable {
        case letters = "Letters", spaces = "Spaces", deletes = "Deletes"

        /// What changed the text. A second space may turn the first one into a full stop.
        init(from old: String, to new: String) {
            self = new.count < old.count ? .deletes : new.count == old.count || new.last == " " ? .spaces : .letters
        }
    }

    struct Numbers: Equatable, Sendable {
        var keys: Int
        /// The loudest moment above 1000 Hz, where the click is. Decibels below full scale.
        var click: Double
        /// The loudest moment below 300 Hz, where the Taptic Engine is, and how long it stays within
        /// 12 dB of it.
        var hum: Double
        var humMilliseconds: Double
        /// The strongest shake, in g.
        var shake: Double
    }

    static let wanted = 10
    static let rate = 16_000.0
    /// A letter comes when the finger lifts, up to a third of a second after the click. The
    /// microphone brings its sound up to a tenth of a second late.
    private static let around = -0.35...0.25

    /// Seconds since the iPhone started, as everything here.
    var soundBegan: Double?
    var sound: [Float] = []
    /// In g, along the three sides of the iPhone.
    var shakes: [(time: Double, force: SIMD3<Double>)] = []
    var keys: [(time: Double, kind: Kind)] = []

    func count(_ kind: Kind) -> Int { keys.count { $0.kind == kind } }
    var isDone: Bool { Kind.allCases.allSatisfy { count($0) >= Self.wanted } }

    func numbers() -> [Kind: Numbers] {
        // Twice each, for a steeper edge.
        let high = Self.high(Self.high(sound, 1000), 1000), low = Self.low(Self.low(sound, 300), 300)
        return Dictionary(uniqueKeysWithValues: Kind.allCases.compactMap { kind in
            let all = keys.filter { $0.kind == kind }.compactMap { numbers(at: $0.time, high, low) }
            guard !all.isEmpty else { return nil }
            return (kind, Numbers(
                keys: all.count, click: Self.middle(all.map(\.click)), hum: Self.middle(all.map(\.hum)),
                humMilliseconds: Self.middle(all.map(\.humMilliseconds)), shake: Self.middle(all.map(\.shake))))
        })
    }

    private func numbers(at time: Double, _ high: [Float], _ low: [Float]) -> Numbers? {
        guard let soundBegan else { return nil }
        let first = Int((time + Self.around.lowerBound - soundBegan) * Self.rate)
        let last = Int((time + Self.around.upperBound - soundBegan) * Self.rate)
        guard first >= 0, last < sound.count else { return nil }
        let loud = low[first...last].map(abs), peak = loud.max() ?? 0
        let long = loud.lastIndex { $0 >= peak / 4 }.map { $0 - (loud.firstIndex { $0 >= peak / 4 } ?? $0) } ?? 0
        let near = shakes.filter { Self.around.contains($0.time - time) }.map(\.force)
        // What the table and gravity do all the time is not the key’s.
        let rest = SIMD3(Self.middle(near.map(\.x)), Self.middle(near.map(\.y)), Self.middle(near.map(\.z)))
        let shake = near.map { force in
            let own = force - rest
            return (own * own).sum().squareRoot()
        }.max() ?? 0
        return Numbers(
            keys: 1, click: Self.decibels(high[first...last].map(abs).max() ?? 0), hum: Self.decibels(peak),
            humMilliseconds: Double(long) / Self.rate * 1000, shake: shake)
    }

    static func report(_ keyboards: [(name: String, numbers: [Kind: Numbers])]) -> String {
        keyboards.map { keyboard in
            ([keyboard.name] + Kind.allCases.compactMap { kind in
                keyboard.numbers[kind].map {
                    String(format: "%@ (%d): click %.1f dB, hum %.1f dB for %.0f ms, shake %.3f g",
                           locale: Locale(identifier: "en_US"), kind.rawValue, $0.keys, $0.click, $0.hum, $0.humMilliseconds, $0.shake)
                }
            }).joined(separator: "\n")
        }.joined(separator: "\n\n")
    }

    private static func decibels(_ level: Float) -> Double { 20 * log10(Double(max(level, 1e-6))) }

    private static func middle(_ values: [Double]) -> Double {
        values.isEmpty ? 0 : values.sorted()[values.count / 2]
    }

    private static func low(_ sound: [Float], _ hertz: Double) -> [Float] {
        let share = share(hertz)
        var last: Float = 0
        return sound.map { last += share * ($0 - last); return last }
    }

    private static func high(_ sound: [Float], _ hertz: Double) -> [Float] {
        // What `low` leaves of the highest sounds would be missing here.
        let whole = 1 / (1 - share(hertz) / (2 - share(hertz)))
        return zip(sound, low(sound, hertz)).map { ($0 - $1) * whole }
    }

    private static func share(_ hertz: Double) -> Float { Float(1 - exp(-2 * .pi * hertz / rate)) }
}
