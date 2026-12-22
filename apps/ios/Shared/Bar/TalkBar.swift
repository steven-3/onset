import SwiftUI

/// The bar and the piece that splits off it. Everything it shows follows from `BarModel.state`.
struct TalkBar: View {
    let model: BarModel
    let metrics: BarMetrics
    /// Pulled up or down by a finger: distance and speed upwards. Returns whether that was enough.
    var onPull: (CGFloat, CGFloat) -> Bool = { _, _ in false }
    var onChoose: (Suggestion) -> Void = { _ in }

    @Namespace private var glass
    @Environment(\.accessibilityReduceMotion) private var reducesMotion

    var body: some View {
        let motion = BarMotion(isReduced: reducesMotion)
        let side = model.state.side
        GlassEffectContainer(spacing: Tokens.Size.undoGap) {
            HStack(alignment: .bottom, spacing: Tokens.Size.undoGap) {
                if let side {
                    SideButton(side: side, metrics: metrics, onRead: model.readText) { model.handle(.sideTapped) }
                        .glassEffectID("side", in: glass)
                        .glassEffectTransition(.matchedGeometry)
                        .transition(.opacity)
                }
                BarBody(model: model, metrics: metrics, motion: motion, onPull: onPull, onChoose: onChoose)
                    .glassEffectID("bar", in: glass)
            }
        }
        .animation(motion.split, value: side)
        .animation(motion.size, value: metrics)
        .animation(motion.size, value: model.state.isTall)
        .accessibilityElement(children: .contain)
        .onMagicTap { model.handle(.toggled) }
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
            HStack(spacing: 6) {
                Image(systemName: "arrow.uturn.backward").font(.system(size: metrics.text - 1, weight: .medium))
                Text(title).font(.system(size: metrics.text, weight: .medium)).lineLimit(1)
            }
            .minimumScaleFactor(0.8)
            .padding(.horizontal, 8)
            .frame(width: metrics.sideWidth(side), height: metrics.barHeight)
            .touchArea(0, metrics.top)
        }
        .buttonStyle(PressStyle())
        .modifier(BarSurface(radius: metrics.barHeight / 2))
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

    var isViolet: Bool { self == .live || self == .held || self == .tall }
    var hasDictate: Bool { self == .rest || self == .message }
}

struct BarBody: View {
    let model: BarModel
    let metrics: BarMetrics
    let motion: BarMotion
    var onPull: (CGFloat, CGFloat) -> Bool
    var onChoose: (Suggestion) -> Void
    @State private var isPullSpent = false

    private var face: BarFace { BarFace(model.state) }
    private var showsSuggestions: Bool {
        metrics.size == .full && model.state == .rest && !model.shownSuggestions.isEmpty
    }

    /// Dictate as a microphone alone, when the word would push something else away.
    private var isNarrow: Bool {
        showsSuggestions
            || model.state.side != nil && !metrics.isLandscape && (metrics.textStep > 0 || hasLongMode)
    }
    private var hasLongMode: Bool { ModeList.name(model.mode).count > 8 }

    var body: some View {
        let isTall = model.state.isTall
        ZStack(alignment: .leading) {
            Color.clear.contentShape(Rectangle()).onTapGesture { model.handle(.toggled) }
                .accessibilityHidden(true)
            content(isTall: isTall)
            BarMark(model: model, metrics: metrics, motion: motion, isShown: showsMark)
        }
        .overlay(alignment: .trailing) {
            if face.hasDictate || face.isViolet {
                TalkControl(model: model, metrics: metrics, face: face, isNarrow: isNarrow)
                    .transition(.opacity)
            }
        }
        .animation(motion.content, value: face)
        .animation(motion.content, value: showsSuggestions)
        .animation(motion.content, value: model.state)
        .frame(maxWidth: .infinity)
        .frame(height: metrics.height(isTall: isTall))
        .background { flood(isTall: isTall) }
        .modifier(BarSurface(radius: metrics.radius(isTall: isTall)))
        .simultaneousGesture(pull)
    }

    private var showsMark: Bool {
        switch face {
        case .rest: !showsSuggestions && !(isNarrow && hasLongMode && metrics.textStep > 0)
        case .finishing: true
        case .live: !model.state.isListening
        default: false
        }
    }

    private var dictateWidth: CGFloat { isNarrow ? metrics.microphoneWidth : metrics.dictateWidth }

    @ViewBuilder private func content(isTall: Bool) -> some View {
        switch face {
        case .rest: BarRest(
            model: model, metrics: metrics, suggestions: showsSuggestions ? model.shownSuggestions : [], hasMark: showsMark, onChoose: onChoose)
            .transition(.opacity)
        case .live: BarLive(model: model, metrics: metrics).transition(.opacity)
        case .held: BarHeld(model: model, metrics: metrics).transition(.opacity)
        case .tall: BarTall(model: model, metrics: metrics).transition(.opacity)
        case .finishing: BarFinishing(model: model, metrics: metrics).transition(.opacity)
        case .message: BarMessage(state: model.state, metrics: metrics, dictateWidth: dictateWidth).transition(.opacity)
        case .notice, .steps: BarNotice(model: model, metrics: metrics).transition(.opacity)
        }
    }

    private func flood(isTall: Bool) -> some View {
        let isOpen = face.isViolet
        let width = face.hasDictate ? dictateWidth : metrics.control
        return FloodShape(
            opening: isOpen && !motion.isReduced ? 1 : 0, buttonWidth: width, inset: metrics.inset,
            radius: metrics.radius(isTall: isTall))
            .fill(model.hasFullAccess ? Palette.accent : Palette.barControl)
            .opacity(face.hasDictate || (isOpen && !motion.isReduced) ? 1 : 0)
            .overlay {
                // Reduce Motion: the violet does not travel, it fades in over the whole bar.
                Rectangle().fill(Palette.accent).opacity(isOpen && motion.isReduced ? 1 : 0)
            }
            .animation(motion.flood(isOpening: isOpen), value: isOpen)
            .animation(motion.content, value: width)
            .allowsHitTesting(false)
    }

    /// Up for every key, down for the compact keyboard.
    private var pull: some Gesture {
        DragGesture(minimumDistance: 12)
            .onChanged { value in
                guard !isPullSpent, isVertical(value) else { return }
                isPullSpent = onPull(-value.translation.height, 0)
            }
            .onEnded { value in
                if !isPullSpent, isVertical(value) { _ = onPull(-value.translation.height, -value.velocity.height) }
                isPullSpent = false
            }
    }
    /// A finger that began on Dictate holds or cancels.
    private func isVertical(_ value: DragGesture.Value) -> Bool {
        abs(value.translation.height) > abs(value.translation.width) && model.state.talk?.isHeld != true
    }
}

/// The mark at the left end, on its way into the waveform and back.
struct BarMark: View {
    let model: BarModel
    let metrics: BarMetrics
    let motion: BarMotion
    let isShown: Bool

    var body: some View {
        let isOpen = model.state.talk != nil
        TimelineView(.animation(paused: !model.state.isFinishing || motion.isReduced)) { time in
            MarkShape(
                opening: isOpen ? 1 : 0, height: metrics.markHeight,
                breath: model.state.isFinishing && !motion.isReduced
                    ? MarkShape.breath(at: time.date.timeIntervalSinceReferenceDate) : [1, 1, 1])
        }
        .environment(\.layoutDirection, .leftToRight)
        .frame(width: metrics.markHeight * MarkShape.aspect, height: metrics.waveHeight)
        .padding(.leading, isOpen ? metrics.waveLead : metrics.markLead)
        .foregroundStyle(isOpen ? Palette.onAccent : Color.primary)
        .opacity(isShown ? 1 : 0)
        .animation(motion.mark(isOpening: isOpen), value: isOpen)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
