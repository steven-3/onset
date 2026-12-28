import AppKit
import InflectCore

/// What the user dictated before: when and where, and below it the words, with those in bold that were looked for. A click
/// on one copies all of it.
struct DictationParts: ShownParts {
    private struct Block {
        let dictation: FfiShownDictations.Dictation
        let frame: CGRect
        let lines: [CTLine]
    }

    private typealias Bar = DesignTokens.Bar
    private let box: CGRect
    private var blocks: [Block] = []
    let bottom: CGFloat
    private(set) var spots: [ShowLayout.Spot] = []
    let spoken: String

    init(_ dictations: FfiShownDictations, box: CGRect) {
        self.box = box
        let most = dictations.all.count == 1 ? 6 : 2
        var y = box.minY
        for (index, dictation) in dictations.all.enumerated() {
            if index > 0 { y += Space.small }
            let lines = Self.lines(dictation.pieces, width: box.width, most: most)
            let frame = CGRect(x: box.minX - Space.small, y: y - Space.unit, width: box.width + 2 * Space.small, height: CGFloat(lines.count + 1) * Bar.showLine + 2 * Space.unit)
            spots.append(ShowLayout.Spot(frame: frame, action: .step(.copy(text: dictation.text)), name: dictation.label))
            blocks.append(Block(dictation: dictation, frame: frame, lines: lines))
            y += CGFloat(lines.count + 1) * Bar.showLine
        }
        bottom = y
        spoken = dictations.all.map { one in [one.when, one.app, one.pieces.map(\.text).joined()].filter { !$0.isEmpty }.joined(separator: ", ") }.joined(separator: ". ")
    }

    private static func lines(_ pieces: [FfiShownDictations.Dictation.Piece], width: CGFloat, most: Int) -> [CTLine] {
        let words = NSMutableAttributedString()
        for piece in pieces { words.append(NSAttributedString(string: piece.text, attributes: [.font: piece.isFound ? ShowType.strong : ShowType.line, .foregroundColor: Ink.barText])) }
        let setter = CTTypesetterCreateWithAttributedString(words), end = words.length
        var lines: [CTLine] = [], from = 0
        while from < end, lines.count < most {
            if lines.count == most - 1 {
                let rest = CTTypesetterCreateLine(setter, CFRange(location: from, length: end - from))
                let token = CTLineCreateWithAttributedString(NSAttributedString(string: "…", attributes: [.font: ShowType.line, .foregroundColor: Ink.barText]))
                lines.append(CTLineCreateTruncatedLine(rest, width, .end, token) ?? rest)
                break
            }
            let length = max(1, CTTypesetterSuggestLineBreak(setter, from, width))
            lines.append(CTTypesetterCreateLine(setter, CFRange(location: from, length: length)))
            from += length
        }
        return lines
    }

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        for block in blocks {
            let one = block.dictation, isLit = lit == .step(.copy(text: one.text))
            var middle = block.frame.minY + Space.unit + Bar.showLine / 2
            let mark = Bar.buddyRowSource, room = box.width - mark - Space.small
            canvas.text(one.when, x: box.minX, width: room, middle: middle, color: Ink.buddySchedule)
            let start = min(room, ceil(PillView.measure(one.when, ShowType.line)) + AlertLayout.whenGap)
            canvas.text(one.app, x: box.minX + start, width: room - start, middle: middle, color: Ink.barMuted)
            if isLit {
                canvas.symbol(canvas.copied ? "checkmark" : "doc.on.doc", at: CGPoint(x: box.maxX - mark / 2, y: middle), fit: mark, color: Ink.barText)
            }
            for line in block.lines {
                middle += Bar.showLine
                canvas.line(line, x: box.minX, middle: middle, font: ShowType.line)
            }
        }
    }
}
