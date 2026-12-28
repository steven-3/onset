import AppKit
import InflectCore

/// One picture over the whole width, or two or three beside each other, each with who made it below.
struct PictureParts: ShownParts {
    private typealias Bar = DesignTokens.Bar
    /// What stands below a picture, and what a click on it does.
    struct Item {
        let title: String
        /// One line below it, or one for each beside others.
        let credit: String
        let credits: [String]
        let image: String
        let size: CGSize
        let action: PillView.Action
        let label: String
        /// Nothing of it may be cut off, as of a screenshot.
        var whole = false
    }
    private struct Part {
        let item: Item
        let image: CGImage?
        let frame: CGRect
    }

    private var all: [Part] = []
    /// Beside others a picture has its name below it. One alone has it as the title of the card.
    private let named: Bool
    private let source: String
    private let right: CGFloat
    let bottom: CGFloat
    private(set) var spots: [ShowLayout.Spot] = []
    let spoken: String

    /// `source` is where several are from. `left` is where the words of the card begin.
    init(_ items: [Item], source: String = "", images: [String: CGImage], box: CGRect, left: CGFloat) {
        named = items.count > 1
        right = box.maxX
        let count = CGFloat(max(items.count, 1)), width = (box.width - (count - 1) * Space.small) / count
        let tallest = items.map { $0.size.height / max($0.size.width, 1) * width }.max() ?? 0
        var height = min(max(tallest, Bar.showPictureMin), named ? Bar.showPictures : Bar.showPicture).rounded()
        let words = named ? Bar.alertRow * 4 : items.first?.credit.isEmpty == false ? Bar.alertRow : 0
        self.source = source
        for (index, item) in items.enumerated() {
            let across = item.size.width / max(item.size.height, 1)
            var frame = CGRect(x: box.minX + CGFloat(index) * (width + Space.small), y: box.minY, width: width, height: height)
            if !named, item.whole || across < 1 {
                // Nothing of it is cut off. When it is narrow it stands below the words.
                frame.size = CGSize(width: min(width, (Bar.showPicture * across).rounded()), height: min(Bar.showPicture, (width / across).rounded()))
                if left + frame.width <= box.maxX { frame.origin.x = left }
            }
            height = frame.height
            all.append(Part(item: item, image: images[item.image], frame: frame))
            spots.append(ShowLayout.Spot(frame: frame, action: item.action, name: item.label))
        }
        bottom = box.minY + height + (words > 0 ? Space.tight + words : 0)
        spoken = items.map(\.title).joined(separator: ", ")
    }

    static func items(_ pictures: [FfiShownPicture]) -> [Item] {
        pictures.map { Item(title: $0.title, credit: $0.credit, credits: [$0.by, $0.licence], image: $0.image, size: CGSize(width: CGFloat($0.width), height: CGFloat($0.height)), action: .source($0.url), label: $0.label) }
    }
    /// Its name is the line of the card.
    static func item(_ shot: FfiShownShot) -> Item {
        Item(title: shot.name, credit: "", credits: [], image: shot.path, size: CGSize(width: CGFloat(shot.width), height: CGFloat(shot.height)), action: .step(.reveal(path: shot.path)), label: shot.label, whole: true)
    }

    func draw(_ canvas: ShowLayout.Canvas, lit: PillView.Action?) {
        for part in all {
            let radius = Radius.card - Space.unit, frame = part.frame
            if let image = part.image {
                canvas.picture(image, in: frame, radius: radius, lit: lit == part.item.action)
            } else {
                canvas.fill(frame, Ink.barControl, radius: radius)
            }
            var middle = frame.maxY + Space.tight + Bar.alertRow / 2
            if named {
                canvas.text(part.item.title, x: frame.minX, width: frame.width, middle: middle)
                middle += Bar.alertRow
            }
            for line in named ? part.item.credits : [part.item.credit] {
                canvas.text(line, x: frame.minX, width: named ? frame.width : right - frame.minX, middle: middle, font: ShowType.small, color: Ink.barMuted)
                middle += Bar.alertRow
            }
        }
        if named, let first = all.first { canvas.text(source, x: first.frame.minX, width: right - first.frame.minX, middle: bottom - Bar.alertRow / 2, font: ShowType.small, color: Ink.barMuted, align: .right) }
    }
}
