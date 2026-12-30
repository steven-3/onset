import AppKit

/// The dither of what stands for an amount on the card of Buddy. A picture is made once for each size and look.
@MainActor enum Dots {
    /// From the foot to the head. `low` is dark enough for white words.
    struct Inks {
        let name: String
        let deep: NSColor
        let low: NSColor
        let full: NSColor
        /// For words on the black card.
        let words: NSColor
    }

    /// The colors of a series, always in this order. The names beside the marks say the same.
    static let series = [
        Inks(name: "blood", deep: Ink.bloodDeep, low: Ink.blood, full: Ink.blood, words: Ink.bloodBright),
        Inks(name: "rose", deep: Ink.showRoseDeep, low: Ink.showRoseLow, full: Ink.buddySchedule, words: Ink.buddySchedule),
        Inks(name: "ember", deep: Ink.showEmberDeep, low: Ink.showEmberLow, full: Ink.showEmber, words: Ink.showEmber),
        Inks(name: "wine", deep: Ink.bloodDeep, low: Ink.showThird, full: Ink.showThird, words: Ink.bloodBright),
        Inks(name: "steel", deep: Ink.barControl, low: Ink.showFourth, full: Ink.showFourth, words: Ink.barMuted),
    ]
    static func inks(_ place: Int) -> Inks { series[place % series.count] }

    /// From little to much: what is hot is bright, so that the amount can be read without its hue.
    static let heat = [Ink.bloodDeep, Ink.blood, Ink.showEmber, Ink.buddySchedule]

    enum Look: Hashable {
        /// Stands on its foot. The least of the way up is still half of the bright ink.
        case standing(Int)
        /// One amount among others: `share` of the highest, and the higher the hotter.
        case hot(share: Double)
        case lying(share: Double, isQuiet: Bool)
        /// Around, clockwise from the top. `to` is where it ends.
        case turning(to: Double)
        /// Lit from the upper left, as Buddy is.
        case ball(Int)
        /// Along the foot of a block, below its words.
        case foot(Int)
        case cell(Double)
    }

    private struct Key: Hashable { let look: Look, columns: Int, rows: Int }
    private static var made: [Key: CGImage] = [:]

    /// None when the user wants more contrast: then the plain color is drawn.
    static func image(_ look: Look, size: CGSize) -> CGImage? {
        guard !NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast else { return nil }
        let columns = Int((size.width / Dither.cell).rounded(.up)), rows = Int((size.height / Dither.cell).rounded(.up))
        let key = Key(look: look, columns: columns, rows: rows)
        if let image = made[key] { return image }
        let (inks, tone) = drawn(look, Double(columns), Double(rows))
        // The first ink is always there, so nothing of the shape is lost.
        let least = 1 / Double(inks.count)
        guard let image = Dither.image(columns: columns, rows: rows, inks: inks.map(\.cgColor), tone: { column, row in
            least + (1 - least) * min(max(tone(Double(column) + 0.5, Double(row) + 0.5), 0), 1)
        }) else { return nil }
        if made.count > 400 { made.removeAll() }
        made[key] = image
        return image
    }

    private static func drawn(_ look: Look, _ columns: Double, _ rows: Double) -> ([NSColor], (Double, Double) -> Double) {
        switch look {
        case .standing(let place):
            let it = inks(place)
            return ([it.deep, it.full], { _, y in 0.45 + 0.75 * (1 - y / rows) })
        case .hot(let share):
            return (heat, { _, y in share * (0.12 + 0.88 * (1 - y / rows)) })
        case .lying(let share, let isQuiet):
            return isQuiet ? ([Ink.bloodDeep, Ink.showThird], { x, _ in 0.8 * x / columns }) : (heat, { x, _ in share * (0.12 + 0.88 * x / columns) })
        case .turning(let to):
            return (heat, { x, y in
                let turn = atan2(x - columns / 2, rows / 2 - y) / (2 * .pi), at = turn < 0 ? turn + 1 : turn
                // The round start lies a little before the top.
                return at > to + 0.06 && at > 0.9 ? 0.1 : 0.1 + 0.8 * min(at, to)
            })
        case .ball(let place):
            let it = inks(place)
            return ([it.deep, it.low], { x, y in 0.55 + 0.95 * ((Dither.ball(x: 2 * x / columns - 1, y: 2 * y / rows - 1) ?? 0.5) - 0.3) / 0.7 })
        case .foot(let place):
            let it = inks(place)
            return ([it.deep, it.low], { _, y in 0.9 * pow(y / rows, 5) })
        case .cell(let amount):
            return (heat, { _, _ in amount })
        }
    }
}
