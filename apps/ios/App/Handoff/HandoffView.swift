import SwiftUI

/// The keyboard could not listen, so Onset does. The user has to get here only once: the words
/// appear while they go back, and the keyboard takes them over.
struct HandoffView: View {
    let listener: Listener
    let purpose: DictationPurpose
    let close: () -> Void

    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.verticalSizeClass) private var height
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.openURL) private var openURL

    private var scene: HandoffScene { HandoffScene(phase: listener.phase, outcome: listener.outcome) }
    private var isLow: Bool { height == .compact }

    var body: some View {
        ScrollView {
            TalkWords(words: words, isListening: listener.isActive)
                .accessibilityHidden(words.text.isEmpty)
                .handoffMargins()
                .padding(.top, Tokens.Space.section)
        }
        .defaultScrollAnchor(.bottom)
        .scrollIndicators(.hidden)
        .fadesAtTop()
        .scrollBounceBehavior(.basedOnSize)
        .safeAreaInset(edge: .top, spacing: 0) { header.handoffMargins() }
        .safeAreaInset(edge: .bottom, spacing: Tokens.Space.section) { bottom }
        .overlay(alignment: .topTrailing) { if !listener.isActive { closeButton } }
        .background(Palette.canvas.ignoresSafeArea())
        .animation(Moves.change(reduceMotion), value: scene)
        .sensoryFeedback(.impact(weight: .medium, intensity: 0.8), trigger: listener.phase) { $1 == .listening }
        // Onset opens on its own screens the next time.
        .onChange(of: listener.isOver) { _, isOver in if isOver { close() } }
    }

    private var bottom: some View {
        VStack(spacing: Tokens.Space.row) {
            control
            Text(OutsideWords.howToGoBack)
                .font(.help)
                .foregroundStyle(Palette.muted)
                .multilineTextAlignment(.center)
                .opacity(scene.leadsBack ? 1 : 0)
                .accessibilityHidden(!scene.leadsBack)
        }
        .frame(maxWidth: Tokens.Size.readableWidth)
        .padding(.horizontal, Tokens.Size.appMargin)
        .padding(.bottom, Tokens.Space.small)
        .frame(maxWidth: .infinity)
    }

    private var words: HeardWords {
        // iOS keeps a picture of the screen the user leaves.
        if purpose.isPrivate, scenePhase != .active { return HeardWords() }
        return listener.outcome.map { HeardWords(settled: $0.result.text) } ?? listener.words
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.small) {
            Text(isLow ? scene.title.replacing("\n", with: " ") : scene.title)
                .font(.pageTitle)
                .foregroundStyle(Palette.text)
                // Two lines on every phone, unless the user asked for large text.
                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                .minimumScaleFactor(0.8)
                .contentTransition(.opacity)
                .accessibilityAddTraits(.isHeader)
            if !scene.line.isEmpty {
                Text(scene.line).font(.words).foregroundStyle(Palette.secondary)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .dynamicTypeSize(...(isLow ? .large : .accessibility2))
        .padding(.top, isLow ? Tokens.Space.row : Tokens.Space.block)
        .padding(.trailing, isLow && !listener.isActive ? Tokens.Space.block : 0)
    }

    @ViewBuilder private var control: some View {
        switch scene.control {
        case .bar:
            HandoffBar(listener: listener, stop: listener.stop) {
                listener.cancel()
                close()
            }
            .transition(.opacity)
        case .none:
            Color.clear.frame(height: Tokens.Size.appBar)
        case .copy:
            CopyTextButton(text: listener.outcome?.result.text ?? "").buttonStyle(.main)
        case .dictate:
            mainButton(OutsideWords.dictate, "mic.fill") {
                listener.dismiss()
                listener.start(purpose, mode: listener.outcome?.result.mode ?? Preferences().mode)
            }
        case .openSettings:
            mainButton(OutsideWords.openSettings, "gearshape") {
                openURL(URL(string: UIApplication.openSettingsURLString)!)
            }
        }
    }

    private func mainButton(_ title: String, _ symbol: String, _ action: @escaping () -> Void) -> some View {
        Button(title, systemImage: symbol, action: action).buttonStyle(.main)
    }

    private var closeButton: some View {
        Button(OutsideWords.close, systemImage: "xmark") {
            listener.dismiss()
            close()
        }
        .buttonStyle(.floating)
        .padding(.trailing, Tokens.Space.row)
    }
}

private extension View {
    func handoffMargins() -> some View {
        frame(maxWidth: Tokens.Size.readableWidth, alignment: .leading)
            .padding(.horizontal, Tokens.Space.section)
            .frame(maxWidth: .infinity)
    }
}

struct HandoffBar: View {
    let listener: Listener
    let stop: () -> Void
    let cancel: () -> Void

    var body: some View {
        HStack(spacing: Tokens.Space.gap) {
            Button(action: cancel) { RecordingButtonLabel(kind: .cancel, size: Tokens.Size.appBarControl) }
                .accessibilityLabel(OutsideWords.cancel)
                .accessibilityHint(OutsideWords.cancelHint)
            RecordingWave(session: listener, microphone: listener.phase == .listening ? .open : .opening)
                .frame(height: Tokens.Wave.waveformMax)
            RecordingTime(session: listener)
            Button(action: stop) { RecordingButtonLabel(kind: .stop, size: Tokens.Size.appBarControl) }
                .accessibilityLabel(OutsideWords.stop)
                .accessibilitySortPriority(1)
        }
        .buttonStyle(PressStyle())
        .padding(Tokens.Space.tight)
        .recordingBar()
    }
}
