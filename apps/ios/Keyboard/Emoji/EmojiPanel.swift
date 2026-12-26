import CoreText
import UIKit

/// The emoji in the place of the letters, as on Apple’s keyboard: groups that scroll sideways, a row
/// of symbols to jump to one, ABC and delete.
///
/// Pictures of all 1900 would not fit into a keyboard’s memory. The collection view keeps only the
/// ones on screen, `EmojiPainter` keeps none, and all of this goes when the keyboard does.
final class EmojiPanel: UIView {
    var onLetters: () -> Void = {}
    var onEvent: (KeyEvent) -> Void = { _ in }
    var onPress: (KeyPress) -> Void = { _ in }

    private let desk: EmojiDesk
    private var groups: [(title: String, items: [Emoji])] = []
    private let flow = UICollectionViewFlowLayout()
    private lazy var grid = UICollectionView(frame: .zero, collectionViewLayout: flow)
    private var titles: [UILabel] = []
    private let letters = PanelKey()
    private let delete = PanelKey()
    private var jumps: [UIButton] = []
    /// Behind the symbol of the group in sight.
    private let mark = CALayer()
    private var group = 0
    private var tones: EmojiTones?
    /// Where the finger was when the skin tones came, and whether it has left there.
    private var start = CGPoint.zero
    private var isSliding = false
    private var laidOut = CGSize.zero
    private lazy var painter = EmojiPainter(size: Tokens.Size.emoji, side: EmojiCell.side, scale: max(1, traitCollection.displayScale))
    private var repeats: Timer?

    private static let symbols = [
        "clock", "face.smiling", "teddybear", "takeoutbag.and.cup.and.straw", "soccerball", "building.2", "lightbulb", "music.note", "flag",
    ]
    private static let titleHeight: CGFloat = 22

    init(_ desk: EmojiDesk) {
        self.desk = desk
        super.init(frame: .zero)
        groups = [("Frequently Used", desk.recent)] + desk.list.groups.map { ($0.title, $0.items) }
        flow.scrollDirection = .horizontal
        flow.minimumLineSpacing = 0
        flow.minimumInteritemSpacing = 0
        grid.backgroundColor = .clear
        grid.showsHorizontalScrollIndicator = false
        // Pages drawn ahead cost memory and are quick to draw.
        grid.isPrefetchingEnabled = false
        // iOS would draw a pale edge below the bar.
        grid.topEdgeEffect.isHidden = true
        grid.dataSource = self
        grid.delegate = self
        grid.register(EmojiCell.self, forCellWithReuseIdentifier: "emoji")
        addSubview(grid)
        for group in groups {
            let title = UILabel()
            title.text = group.title.uppercased()
            title.font = .systemFont(ofSize: Tokens.Size.barSmallText, weight: .semibold)
            title.textColor = .tertiaryLabel
            title.accessibilityTraits = .header
            grid.addSubview(title)
            titles.append(title)
        }
        let hold = UILongPressGestureRecognizer(target: self, action: #selector(held))
        hold.minimumPressDuration = KeyTiming.optionsAfter
        hold.delegate = self
        grid.addGestureRecognizer(hold)

        letters.setTitle("ABC", for: .normal)
        letters.accessibilityLabel = "Letters"
        letters.addAction(UIAction { [weak self] _ in self?.onPress(.other) }, for: .touchDown)
        letters.addAction(UIAction { [weak self] _ in self?.onLetters() }, for: .touchUpInside)
        delete.setImage(UIImage(systemName: "delete.left"), for: .normal)
        delete.accessibilityLabel = "Delete"
        delete.addAction(UIAction { [weak self] _ in self?.pressDelete() }, for: .touchDown)
        delete.addAction(UIAction { [weak self] _ in self?.liftDelete() }, for: [.touchUpInside, .touchUpOutside, .touchCancel])
        for (index, symbol) in Self.symbols.enumerated() {
            let jump = UIButton(type: .custom)
            jump.setImage(UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 16)), for: .normal)
            jump.accessibilityLabel = groups.indices.contains(index) ? groups[index].title : nil
            jump.addAction(UIAction { [weak self] _ in self?.go(to: index) }, for: .touchDown)
            jumps.append(jump)
        }
        mark.cornerRadius = Tokens.Size.emojiMark / 2
        layer.addSublayer(mark)
        ([letters, delete] + jumps).forEach(addSubview)
        mark(0)
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("made in code only") }

    // MARK: Layout

    override func layoutSubviews() {
        super.layoutSubviews()
        let isLow = bounds.height < 180
        let bar: CGFloat = isLow ? 34 : 42, margin = isLow ? Tokens.Size.keyMarginLandscape : Tokens.Size.keyMargin
        let side: CGFloat = isLow ? 56 : 42
        letters.frame = CGRect(x: margin, y: bounds.maxY - bar, width: side, height: bar)
        delete.frame = CGRect(x: bounds.maxX - margin - side, y: bounds.maxY - bar, width: side, height: bar)
        let room = delete.frame.minX - letters.frame.maxX, each = room / CGFloat(jumps.count)
        for (index, jump) in jumps.enumerated() {
            jump.frame = CGRect(x: letters.frame.maxX + CGFloat(index) * each, y: bounds.maxY - bar, width: each, height: bar)
        }
        grid.frame = CGRect(x: 0, y: 0, width: bounds.width, height: bounds.height - bar)
        placeMark()
        guard grid.bounds.size != laidOut else { return }
        laidOut = grid.bounds.size
        let rows = max(2, ((laidOut.height - Self.titleHeight) / 36).rounded(.down))
        let high = ((laidOut.height - Self.titleHeight) / rows).rounded(.down)
        flow.itemSize = CGSize(width: Tokens.Size.emojiCell, height: high)
        flow.sectionInset = UIEdgeInsets(top: Self.titleHeight, left: 3, bottom: 0, right: Tokens.Size.emojiGroup)
        flow.invalidateLayout()
        grid.layoutIfNeeded()
        for (section, title) in titles.enumerated() {
            guard let first = flow.layoutAttributesForItem(at: IndexPath(item: 0, section: section)) else { continue }
            title.frame = CGRect(x: first.frame.minX + 9, y: 0, width: title.intrinsicContentSize.width, height: Self.titleHeight)
        }
    }

    // MARK: Groups

    private func go(to group: Int) {
        onPress(.other)
        guard let first = flow.layoutAttributesForItem(at: IndexPath(item: 0, section: group)) else { return }
        let end = max(0, grid.contentSize.width - grid.bounds.width)
        grid.setContentOffset(CGPoint(x: min(end, first.frame.minX - flow.sectionInset.left), y: 0), animated: false)
        mark(group)
    }

    private func placeMark() {
        let side = Tokens.Size.emojiMark, middle = jumps[group].center
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        mark.frame = CGRect(x: middle.x - side / 2, y: middle.y - side / 2, width: side, height: side)
        mark.backgroundColor = Tokens.Colors.keyPressed.uiColor.resolvedColor(with: traitCollection).cgColor
        CATransaction.commit()
    }

    private func mark(_ group: Int) {
        self.group = group
        placeMark()
        for (index, jump) in jumps.enumerated() {
            jump.tintColor = index == group ? .label : .secondaryLabel
            jump.isSelected = index == group
        }
    }

    // MARK: Delete

    private func pressDelete() {
        onPress(.delete)
        onEvent(.deleteCharacter)
        repeats(after: KeyTiming.repeatAfter, since: ProcessInfo.processInfo.systemUptime)
    }

    private func repeats(after delay: TimeInterval, since start: TimeInterval) {
        repeats?.invalidate()
        let timer = Timer(timeInterval: delay, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                let isWords = ProcessInfo.processInfo.systemUptime - start >= KeyTiming.wordsAfter
                self.onPress(isWords ? .deleteWords : .deleteAgain)
                for _ in 0..<(isWords ? 2 : 1) { self.onEvent(isWords ? .deleteWord : .deleteCharacter) }
                self.repeats(after: isWords ? KeyTiming.wordsEvery : KeyTiming.repeatEvery, since: start)
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        repeats = timer
    }

    private func liftDelete() {
        repeats?.invalidate()
        repeats = nil
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { liftDelete() }
    }

    // MARK: Skin tones

    private func emoji(at path: IndexPath) -> Emoji { groups[path.section].items[path.item] }

    /// The emoji under the finger with its yellow self, if it comes in skin tones.
    private func toned(at point: CGPoint) -> (path: IndexPath, emoji: Emoji)? {
        guard let path = grid.indexPathForItem(at: point) else { return nil }
        let emoji = emoji(at: path)
        // One used lately stands there in its tone already.
        let plain = emoji.tones == .none ? desk.list.plain(emoji.text) ?? emoji : emoji
        return plain.tones == .none ? nil : (path, plain)
    }

    /// A slow tap on any other emoji stays a tap.
    override func gestureRecognizerShouldBegin(_ hold: UIGestureRecognizer) -> Bool {
        toned(at: hold.location(in: grid)) != nil
    }

    /// Held, a hand or a person shows itself in every skin tone, and the finger chooses one.
    @objc private func held(_ hold: UILongPressGestureRecognizer) {
        switch hold.state {
        case .began:
            guard let (path, emoji) = toned(at: hold.location(in: grid)), let cell = grid.cellForItem(at: path) else { return }
            onPress(.accent)
            let shown = path.section == 0 ? self.emoji(at: path).text : desk.shown(emoji)
            let row = EmojiTones(emoji, shown: shown, over: cell.convert(cell.bounds, to: self), in: bounds, painter: painter)
            start = hold.location(in: self)
            addSubview(row)
            tones = row
        case .changed:
            // A finger that rests is never quite still, and the row stands off to the side of it.
            let point = hold.location(in: self)
            guard isSliding || hypot(point.x - start.x, point.y - start.y) > 10 else { return }
            isSliding = true
            if tones?.choose(at: point) == true { onPress(.accent) }
        case .ended:
            if let tones {
                desk.choose(tones.emoji, tone: tones.chosen == 0 ? nil : tones.chosen - 1)
                grid.reloadData()
            }
            dropTones()
        default:
            dropTones()
        }
    }

    private func dropTones() {
        tones?.removeFromSuperview()
        tones = nil
        isSliding = false
    }
}

extension EmojiPanel: UICollectionViewDataSource, UICollectionViewDelegate, UIGestureRecognizerDelegate {
    func numberOfSections(in collectionView: UICollectionView) -> Int { groups.count }
    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int) -> Int { groups[section].items.count }

    func collectionView(_ collectionView: UICollectionView, cellForItemAt path: IndexPath) -> UICollectionViewCell {
        let cell = collectionView.dequeueReusableCell(withReuseIdentifier: "emoji", for: path) as! EmojiCell
        let emoji = emoji(at: path)
        cell.show(painter.picture(of: path.section == 0 ? emoji.text : desk.shown(emoji)), name: String(emoji.name))
        return cell
    }

    func collectionView(_ collectionView: UICollectionView, didSelectItemAt path: IndexPath) {
        onPress(.character)
        let emoji = emoji(at: path)
        if path.section == 0 { desk.write(emoji.text) } else { desk.choose(emoji) }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard scrollView.isTracking || scrollView.isDecelerating else { return }
        let edge = scrollView.contentOffset.x + bounds.width / 3
        mark(titles.lastIndex { $0.frame.minX <= edge } ?? 0)
    }
}

private final class EmojiCell: UICollectionViewCell {
    static let side: CGFloat = 44
    private let picture = CALayer()

    override init(frame: CGRect) {
        super.init(frame: frame)
        contentView.layer.addSublayer(picture)
        isAccessibilityElement = true
        accessibilityTraits = .keyboardKey
    }
    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("made in code only") }

    override func layoutSubviews() {
        super.layoutSubviews()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.frame = CGRect(x: (bounds.width - Self.side) / 2, y: (bounds.height - Self.side) / 2, width: Self.side, height: Self.side)
        CATransaction.commit()
    }

    func show(_ image: CGImage?, name: String) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.contents = image
        CATransaction.commit()
        accessibilityLabel = name
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        picture.contents = nil
    }

    override var isHighlighted: Bool { didSet { alpha = isHighlighted ? 0.5 : 1 } }
}

/// ABC and delete.
private final class PanelKey: UIButton {
    override init(frame: CGRect) {
        super.init(frame: frame)
        titleLabel?.font = .systemFont(ofSize: Tokens.Size.barTextFull)
        setTitleColor(.label, for: .normal)
        tintColor = .label
        accessibilityTraits = .keyboardKey
    }
    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("made in code only") }
    override var isHighlighted: Bool { didSet { alpha = isHighlighted ? 0.4 : 1 } }
}

/// The row of skin tones over a held emoji: yellow first, then light to dark. The one it has now is chosen.
private final class EmojiTones: UIView {
    let emoji: Emoji
    private(set) var chosen: Int
    private var cells: [CALayer] = []
    private let mark = UIView()

    init(_ emoji: Emoji, shown: String, over cell: CGRect, in area: CGRect, painter: EmojiPainter) {
        self.emoji = emoji
        let texts = [emoji.text] + emoji.toned, side = EmojiCell.side, inset: CGFloat = 6
        chosen = texts.firstIndex(of: shown) ?? 0
        let size = CGSize(width: side * CGFloat(texts.count) + 2 * inset, height: side + 2 * inset)
        // Above the finger, or below it in the first row: iOS cuts off what leaves the keyboard.
        let above = cell.minY - size.height - 4
        let x = min(max(4, cell.midX - size.width / 2), area.width - size.width - 4)
        super.init(frame: CGRect(x: x, y: above >= 0 ? above : cell.maxY + 4, width: size.width, height: size.height))
        backgroundColor = Tokens.Colors.keyPopover.uiColor
        layer.cornerRadius = Tokens.Size.accentsRadius
        layer.cornerCurve = .continuous
        layer.shadowColor = Tokens.Colors.barShadow.uiColor.cgColor
        layer.shadowOpacity = 0.2
        layer.shadowRadius = 12
        mark.backgroundColor = Tokens.Colors.accentChosen.uiColor
        mark.layer.cornerRadius = Tokens.Size.accentRadius
        addSubview(mark)
        for (index, text) in texts.enumerated() {
            let cell = CALayer()
            cell.frame = CGRect(x: inset + CGFloat(index) * side, y: inset, width: side, height: side)
            cell.contents = painter.picture(of: text)
            layer.addSublayer(cell)
            cells.append(cell)
        }
        mark.frame = cells[chosen].frame
    }
    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("made in code only") }

    /// True when the finger went to another one.
    func choose(at point: CGPoint) -> Bool {
        let x = point.x - frame.minX
        let index = cells.lastIndex { $0.frame.minX <= x } ?? 0
        defer { (chosen, mark.frame) = (index, cells[index].frame) }
        return index != chosen
    }
}

extension EmojiList {
    /// From the keyboard’s bundle, without the emoji this iOS has no picture for.
    static func bundled() -> EmojiList {
        let file = Bundle.main.url(forResource: "emoji", withExtension: "txt").flatMap { try? String(contentsOf: $0, encoding: .utf8) }
        let font = CTFontCreateWithName("AppleColorEmoji" as CFString, 20, nil)
        return EmojiList(file ?? "") { text in
            let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: font]))
            // Unknown, it falls apart into pieces or comes from another font.
            guard CTLineGetGlyphCount(line) == 1, let run = (CTLineGetGlyphRuns(line) as? [CTRun])?.first,
                  let used = (CTRunGetAttributes(run) as NSDictionary)[kCTFontAttributeName] else { return false }
            return CTFontCopyPostScriptName(used as! CTFont) as String == "AppleColorEmoji"
        }
    }
}
