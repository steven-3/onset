import AppKit
import InflectCore

/// The files that fit, to pick one from: its name, and in a quiet second line the folder and the day. A click opens it, and
/// the sign at the right shows it in the Finder.
struct FileParts: ShownParts {
    private struct Block {
        let row: FfiShownFiles.Row
        let frame: CGRect
        let sign: CGRect
    }

    private typealias Bar = DesignTokens.Bar
    private let box: CGRect
    private let note: String
    private var blocks: [Block] = []
    let bottom: CGFloat
    private(set) var spots: [ShowLayout.Spot] = []
    let spoken: String

    init(_ files: FfiShownFiles, box: CGRect) {
        (self.box, note) = (box, files.note)
        let high = 2 * Bar.showLine + 2 * Space.unit, side = Bar.showLine + 2 * Space.unit
        var y = box.minY
        for row in files.rows {
            let right = box.maxX + Space.small
            let sign = CGRect(x: right - side, y: y + (high - side) / 2, width: side, height: side)
            let frame = CGRect(x: box.minX - Space.small, y: y, width: sign.minX - Space.unit - box.minX + Space.small, height: high)
            blocks.append(Block(row: row, frame: frame, sign: sign))
            spots.append(ShowLayout.Spot(frame: frame, action: .pickFile(row.id, shows: false), name: row.label))
            spots.append(ShowLayout.Spot(frame: sign, action: .pickFile(row.id, shows: true), name: row.showLabel))
            y += high
        }
        bottom = y + (note.isEmpty ? 0 : Bar.showLine)
        spoken = (files.rows.map(\.label) + [note]).filter { !$0.isEmpty }.joined(separator: ". ")
    }

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        for block in blocks {
            let row = block.row, room = block.frame.maxX - Space.small - box.minX
            let middle = block.frame.minY + Space.unit + Bar.showLine / 2
            canvas.text(row.name, x: box.minX, width: room, middle: middle)
            let day = ceil(PillView.measure(row.day, ShowType.line)), gap = row.day.isEmpty || row.folder.isEmpty ? 0 : AlertLayout.whenGap
            let folder = min(ceil(PillView.measure(row.folder, ShowType.line)), room - day - gap)
            canvas.text(row.folder, x: box.minX, width: folder, middle: middle + Bar.showLine, color: Ink.buddySchedule)
            canvas.text(row.day, x: box.minX + folder + gap, width: day, middle: middle + Bar.showLine, color: Ink.barMuted)
            canvas.symbol("folder", at: CGPoint(x: block.sign.midX, y: block.sign.midY), fit: Bar.buddyRowSource,
                          color: lit == .pickFile(row.id, shows: true) ? Ink.barText : Ink.barMuted)
        }
        canvas.text(note, x: box.minX, width: box.width, middle: bottom - Bar.showLine / 2, color: Ink.barMuted)
    }
}
