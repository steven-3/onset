#if DEBUG
import OnsetText
import UIKit

/// The keys and the typing engine on a page of their own, for looking at them and trying them
/// without a text field from another app. Debug builds only.
final class KeyGallery: UIViewController {
    private let text = UILabel()
    private let words = UILabel()
    private let keys = KeySurface()
    private let engine: TypingEngine
    private var before = "" { didSet { text.text = before + "|" } }
    private var after = ""
    private var height: NSLayoutConstraint?

    init(vocabulary: [Term] = []) {
        engine = TypingEngine(vocabulary: vocabulary)
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("made in code only") }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .secondarySystemBackground
        text.numberOfLines = 0
        text.font = .preferredFont(forTextStyle: .title3)
        words.font = .preferredFont(forTextStyle: .body)
        words.textAlignment = .center
        for part in [text, words, keys] {
            part.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(part)
        }
        let height = keys.heightAnchor.constraint(equalToConstant: Tokens.Size.fullHeight)
        self.height = height
        NSLayoutConstraint.activate([
            text.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 16),
            text.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            text.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
            words.topAnchor.constraint(equalTo: keys.topAnchor, constant: 12),
            words.centerXAnchor.constraint(equalTo: keys.centerXAnchor),
            keys.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            keys.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            keys.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
            height,
        ])
        keys.onEvent = { [weak self] event in self?.handle(event) }
        before = ""
        follow()
    }

    private func handle(_ event: KeyEvent) {
        switch event {
        case .moveCursor(let steps):
            let all = before + after
            let place = min(all.count, max(0, before.count + steps))
            before = String(all.prefix(place))
            after = String(all.dropFirst(place))
            engine.contextChanged(before: before, after: after)
        case .show(let layer):
            show(layer)
        case .resize(let size):
            show(size == .full ? .letters : .compact)
        default:
            let edit = engine.edit(for: event, before: before, after: after)
            before = String(before.dropLast(edit.delete)) + edit.insert
        }
        follow()
    }

    private func show(_ layer: KeyLayer) {
        height?.constant = BarMetrics(size: layer == .compact ? .compact : .full, isLandscape: traitCollection.verticalSizeClass == .compact)
            .keyboardHeight(isTall: false)
        keys.shown = layer
    }

    private func follow() {
        keys.follow(engine)
        words.text = engine.suggestions.map { $0.isVerbatim ? "“\($0.text)”" : $0.text }.joined(separator: "   |   ")
    }
}
#endif
