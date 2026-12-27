import SwiftUI

/// The bar and the piece that splits off it. Everything it shows follows from `BarModel.state`.
struct TalkBar: View {
    let model: BarModel
    let metrics: BarMetrics
    /// Its search takes the bar’s left side while the emoji are open.
    var desk: EmojiDesk?
    /// Pulled up or down by a finger: distance and speed upwards. Returns whether that was enough.
    var onPull: (CGFloat, CGFloat) -> Bool = { _, _ in false }
    var onChoose: (Suggestion) -> Void = { _ in }
    var onCompact: () -> Void = {}

    @Environment(\.accessibilityReduceMotion) private var reducesMotion

    var body: some View {
        let side = model.state.side
        HStack(alignment: .bottom, spacing: Tokens.Size.undoGap) {
            if let side {
                SideButton(side: side, metrics: metrics, onRead: model.readText) { model.handle(.sideTapped) }
                    .transition(.opacity)
            }
            BarBody(model: model, metrics: metrics, desk: desk, onPull: onPull, onChoose: onChoose, onCompact: onCompact)
        }
        .background { BarGlass(side: side, isTall: model.state.isTall, metrics: metrics) }
        .animation(Moves.grow(reducesMotion), value: side)
        .animation(Moves.grow(reducesMotion), value: metrics)
        .animation(Moves.grow(reducesMotion), value: model.state.isTall)
        .accessibilityElement(children: .contain)
        .onMagicTap { model.handle(.toggled) }
    }
}

/// What the bar at rest and the piece beside it are made of. Behind them, because glass keeps what
/// lies in it as it was while that fades, and draws its rim over it.
private struct BarGlass: View {
    let side: SidePiece?
    let isTall: Bool
    let metrics: BarMetrics

    @Namespace private var glass

    var body: some View {
        let radius = metrics.radius(isTall: isTall)
        GlassEffectContainer(spacing: Tokens.Size.undoGap) {
            HStack(alignment: .bottom, spacing: Tokens.Size.undoGap) {
                if let side {
                    Color.clear.frame(width: metrics.sideWidth(side), height: metrics.barHeight)
                        .glassEffect(.regular, in: Capsule(style: .circular))
                        .glassEffectID("side", in: glass)
                        .glassEffectTransition(.matchedGeometry)
                }
                Color.clear
                    .glassEffect(.regular, in: RoundedRectangle(cornerRadius: radius, style: .circular))
                    .glassEffectID("bar", in: glass)
            }
        }
        // Its shadow would end in a line where iOS ends our view.
        .clipShape(BarPieces(
            side: side.map(metrics.sideWidth) ?? 0, gap: side == nil ? 0 : Tokens.Size.undoGap,
            sideHeight: metrics.barHeight, radius: radius))
    }
}

/// Undo or Restore.
struct SideButton: View {
    let side: SidePiece
    let metrics: BarMetrics
    var onRead: () -> Void = {}
    let action: () -> Void

    var body: some View {
        let title = side == .undo ? BarCopy.undo : BarCopy.restore
        Button(action: action) {
            HStack(spacing: Tokens.Space.tight) {
                Image(systemName: "arrow.uturn.backward").font(.system(size: metrics.quietText, weight: .medium))
                Text(title).font(.system(size: metrics.text, weight: .medium)).lineLimit(1)
            }
            .minimumScaleFactor(0.8)
            .padding(.horizontal, Tokens.Space.small)
            .frame(width: metrics.sideWidth(side), height: metrics.barHeight)
            .touchArea(0, metrics.top)
        }
        .buttonStyle(PressStyle())
        .largeContent(title, symbol: "arrow.uturn.backward")
        .accessibilityLabel(side == .undo ? BarCopy.Spoken.undo : BarCopy.Spoken.restore)
        .accessibilityHint(side == .undo ? BarCopy.Spoken.undoHint : "")
        .accessibilityInputLabels([title])
        .accessibilityAction(named: BarCopy.Spoken.readText, onRead)
        .accessibilitySortPriority(4)
    }
}

/// What stands in the bar.
enum BarFace: Equatable {
    case rest, live, held, tall, finishing, message, notice, steps

    init(_ state: BarState) {
        self = switch state {
        case .rest, .undoable, .cancelled(showsMode: true): .rest
        case .opening(let talk, _), .listening(let talk):
            talk.wordsInBar ? .tall : talk.isHeld ? .held : .live
        case .finishing: .finishing
        case .inserted, .cancelled(showsMode: false): .message
        case .notice: .notice
        case .fullAccessSteps: .steps
        }
    }

    /// The microphone is open or opening.
    var isOpen: Bool { self == .live || self == .held || self == .tall }
    /// The dark capsule stands from the first touch until the dictation is dealt with.
    var isRecordingBar: Bool { self != .rest }
    var hasDictate: Bool { self == .rest || self == .message }
}

struct BarBody: View {
    let model: BarModel
    let metrics: BarMetrics
    let desk: EmojiDesk?
    var onPull: (CGFloat, CGFloat) -> Bool
    var onChoose: (Suggestion) -> Void
    var onCompact: () -> Void
    @State private var isPullSpent = false
    @State private var lastPull = LastPull()
    @Environment(\.accessibilityReduceMotion) private var reducesMotion

    private var face: BarFace { BarFace(model.state) }
    private var showsSuggestions: Bool {
        metrics.size == .full && model.state == .rest && !model.shownSuggestions.isEmpty
    }

    /// Dictate as a microphone alone, when the word would push something else away.
    private var isNarrow: Bool {
        showsSuggestions || face == .rest && emoji != .away
            || model.state.side != nil && !metrics.isLandscape && (metrics.textStep > 0 || hasLongMode)
    }
    private var emoji: EmojiDesk.Place { desk?.place ?? .away }
    private var hasLongMode: Bool { ModeList.name(model.mode).count > 8 }

    var body: some View {
        let isTall = model.state.isTall
        let shape = RoundedRectangle(cornerRadius: metrics.radius(isTall: isTall), style: .circular)
        ZStack(alignment: .leading) {
            Color.clear.contentShape(Rectangle()).onTapGesture { model.handle(.toggled) }
                .accessibilityHidden(true)
            // Under a finger that has pulled the bar to another size a button is no longer meant.
            content.disabled(isPullSpent)
        }
        .overlay(alignment: .trailing) {
            if face.hasDictate && !(face == .rest && emoji == .search) || face.isOpen {
                TalkControl(model: model, metrics: metrics, face: face, isNarrow: isNarrow)
                    .transition(.opacity)
            }
        }
        .animation(Moves.change(reducesMotion), value: face)
        .animation(Moves.change(reducesMotion), value: showsSuggestions)
        .animation(Moves.change(reducesMotion), value: emoji)
        .animation(Moves.change(reducesMotion), value: model.state)
        .frame(maxWidth: .infinity)
        .frame(height: metrics.height(isTall: isTall))
        // Apart from the height, which moves with the keyboard.
        .animation(Moves.change(reducesMotion)) {
            $0.recordingBar(isOn: face.isRecordingBar, in: GrowingBar(
                growth: face.isRecordingBar || reducesMotion ? 1 : 0, radius: metrics.radius(isTall: isTall),
                button: CGSize(width: dictateWidth, height: metrics.control), inset: metrics.inset))
        }
        .clipShape(shape)
        .simultaneousGesture(pull)
    }

    private var dictateWidth: CGFloat { isNarrow ? metrics.microphoneWidth : metrics.dictateWidth }

    @ViewBuilder private var content: some View {
        switch face {
        case .rest where desk != nil && emoji != .away:
            BarEmoji(desk: desk!, metrics: metrics).transition(.opacity)
        case .rest: BarRest(
            model: model, metrics: metrics, suggestions: showsSuggestions ? model.shownSuggestions : [],
            // Beside a long name or Undo there is no room for it.
            onCompact: metrics.size == .full && model.state.side == nil ? { ifMeant(onCompact) } : nil,
            onMode: { ifMeant { model.handle(.modeTapped) } }, onChoose: { word in ifMeant { onChoose(word) } })
            .transition(.opacity)
        case .live, .finishing: BarLive(model: model, metrics: metrics).transition(.opacity)
        case .held: BarHeld(model: model, metrics: metrics).transition(.opacity)
        case .tall: BarTall(model: model, metrics: metrics).transition(.opacity)
        case .message: BarMessage(state: model.state, metrics: metrics, dictateWidth: dictateWidth).transition(.opacity)
        case .notice, .steps: BarNotice(model: model, metrics: metrics).transition(.opacity)
        }
    }

    /// Up for every key, down for the compact keyboard.
    private var pull: some Gesture {
        DragGesture(minimumDistance: Tokens.Space.gap)
            .onChanged { value in
                guard !isPullSpent, isVertical(value) else { return }
                isPullSpent = onPull(-value.translation.height, 0)
                if isPullSpent { lastPull.at = .now }
            }
            .onEnded { value in
                if !isPullSpent, isVertical(value) { isPullSpent = onPull(-value.translation.height, -value.velocity.height) }
                if isPullSpent { lastPull.at = .now }
                DispatchQueue.main.async { isPullSpent = false }
            }
    }
    /// The button below the finger may hear of the lift only after `isPullSpent` is false again, or
    /// before `disabled` has reached it. So it asks here too, and nobody taps this soon after a pull.
    private func ifMeant(_ action: () -> Void) {
        if let at = lastPull.at, isPullSpent || .now - at < .milliseconds(300) { return }
        action()
    }

    /// A finger that began on Dictate holds or cancels.
    private func isVertical(_ value: DragGesture.Value) -> Bool {
        abs(value.translation.height) > abs(value.translation.width) && !model.isPressed
    }
}

/// When the bar was last pulled to another size. Not a value of the view, so that it is true at once.
private final class LastPull { var at: ContinuousClock.Instant? }
