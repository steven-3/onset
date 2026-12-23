import Foundation

/// Where a finger that slides on the space bar takes the cursor.
///
/// iOS lets a keyboard move the cursor by characters only and does not say where a line wraps. So up
/// and down go by the line breaks in the text, and in a long paragraph by a line of `width`
/// characters, which is about what an iPhone shows. iOS is also late to tell where the cursor is, so
/// this keeps count itself for as long as the finger moves.
struct CursorPath {
    static let width = 40

    private let text: [Character]
    private(set) var place: Int
    /// Up and down keep to it, also across a short line.
    private var column: Int?

    init(before: String, after: String) {
        text = Array(before) + Array(after)
        place = before.count
    }

    /// How far to move, in what iOS counts: UTF-16 units.
    mutating func move(by steps: Int) -> Int {
        column = nil
        let wanted = place + steps
        // Beyond what iOS showed us it counts for itself.
        return go(to: min(max(wanted, 0), text.count)) + wanted - place
    }

    mutating func move(lines: Int) -> Int {
        // iOS shows no more than the paragraph in some apps. A step over its end shows the next one.
        if place == 0, lines < 0 { return -1 }
        if place == text.count, lines > 0 { return 1 }
        let rows = rows(), row = rows.lastIndex { $0.start <= place } ?? 0
        let column = column ?? place - rows[row].start
        self.column = column
        guard rows.indices.contains(row + lines) else { return go(to: lines < 0 ? 0 : text.count) }
        let target = rows[row + lines]
        return go(to: min(target.start + column, target.end))
    }

    private mutating func go(to wanted: Int) -> Int {
        defer { place = wanted }
        let passed = text[min(place, wanted)..<max(place, wanted)].reduce(0) { $0 + $1.utf16.count }
        return wanted < place ? -passed : passed
    }

    /// `end` is the last place in the row where the cursor can stand.
    private func rows() -> [(start: Int, end: Int)] {
        var rows: [(start: Int, end: Int)] = [], start = 0, afterSpace = 0
        for (index, character) in text.enumerated() {
            if character.isNewline {
                rows.append((start, index))
                (start, afterSpace) = (index + 1, index + 1)
            } else if character == " " {
                afterSpace = index + 1
            } else if index - start >= Self.width {
                let next = afterSpace > start ? afterSpace : index
                rows.append((start, next - 1))
                start = next
            }
        }
        return rows + [(start, text.count)]
    }
}
