import SwiftUI

/// The keyboard could not listen, so Onset does. The user has to get here only once: the words
/// appear while they go back, and the keyboard takes them over.
struct HandoffView: View {
    let listener: Listener
    let close: () -> Void

    @Environment(\.verticalSizeClass) private var height
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.openURL) private var openURL
    @ScaledMetric(relativeTo: .largeTitle) private var titleSize = 30

    private var scene: HandoffScene { HandoffScene(phase: listener.phase, outcome: listener.outcome) }
    private var isLow: Bool { height == .compact }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            HandoffWords(words: words, isLive: listener.isActive)
                .padding(.vertical, isLow ? 8 : 24)
            control.padding(.horizontal, 21 - 24)
            SwipeCue()
                .id(scene.leadsBack)
                .opacity(scene.leadsBack ? 1 : 0)
                .padding(.top, isLow ? 12 : 70)
                .padding(.bottom, isLow ? 12 : 24)
        }
        .padding(.horizontal, 24)
        .frame(maxWidth: 600)
        .frame(maxWidth: .infinity)
        .overlay(alignment: .topTrailing) { if !listener.isActive { closeButton } }
        .ignoresSafeArea(edges: isLow ? [] : .bottom)
        .background(Palette.canvas.ignoresSafeArea())
        .animation(reduceMotion ? .easeOut(duration: Tokens.Seconds.reduced) : .smooth(duration: 0.3), value: scene)
        .sensoryFeedback(.impact(weight: .medium, intensity: 0.8), trigger: listener.phase) { $1 == .listening }
        // The keyboard has the words. Onset opens on its own screens the next time.
        .onChange(of: listener.outcome?.delivered) { _, delivered in if delivered == true { close() } }
    }

    private var words: HeardWords {
        listener.outcome.map { HeardWords(settled: $0.result.text) } ?? listener.words
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(isLow ? scene.title.replacing("\n", with: " ") : scene.title)
                .font(.system(size: titleSize, weight: .bold))
                .foregroundStyle(Palette.text)
                // Two lines on every phone, unless the user asked for large text.
                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                .minimumScaleFactor(0.8)
                .contentTransition(.opacity)
                .accessibilityAddTraits(.isHeader)
            if !scene.line.isEmpty {
                Text(scene.line).font(.body).foregroundStyle(Palette.muted)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .dynamicTypeSize(...(isLow ? .large : .accessibility2))
        .padding(.top, isLow ? 16 : 60)
        .padding(.trailing, isLow && !listener.isActive ? 52 : 0)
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
            CopyButton(text: listener.outcome?.result.text ?? "")
        case .dictate:
            mainButton(OutsideWords.dictate, "mic.fill") {
                listener.dismiss()
                listener.start(.handoff, mode: listener.outcome?.result.mode ?? Preferences().mode)
            }
        case .openSettings:
            mainButton(OutsideWords.openSettings, "gearshape") {
                openURL(URL(string: UIApplication.openSettingsURLString)!)
            }
        }
    }

    private func mainButton(_ title: String, _ symbol: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: symbol)
                .font(.headline).foregroundStyle(Palette.onAccent)
                .frame(maxWidth: .infinity, minHeight: Tokens.Size.appBar - 14)
        }
        .buttonStyle(.glassProminent).tint(Palette.accent)
    }

    private var closeButton: some View {
        Button(OutsideWords.close, systemImage: "xmark") {
            listener.dismiss()
            close()
        }
        .buttonStyle(PressedStyle())
        .labelStyle(.iconOnly).font(.system(size: 17, weight: .semibold))
        .foregroundStyle(Palette.text)
        .frame(width: 44, height: 44)
        .glassEffect(.regular.interactive(), in: .circle)
        .padding(.trailing, 16).padding(.top, 8)
    }
}

/// The words so far, newest at the bottom. What may still change is quieter.
struct HandoffWords: View {
    let words: HeardWords
    var isLive = true
    @ScaledMetric(relativeTo: .largeTitle) private var size = 28

    var body: some View {
        ScrollView {
            text
                .font(.system(size: min(size, 53), weight: .semibold))
                .lineHeight(.exact(points: min(size, 53) * 36 / 28))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, 40)
        }
        .defaultScrollAnchor(.bottom)
        .defaultScrollAnchor(.bottom, for: .sizeChanges)
        .defaultScrollAnchor(.bottom, for: .alignment)
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .mask {
            VStack(spacing: 0) {
                LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom).frame(height: 40)
                Color.black
            }
        }
        .accessibilityElement()
        .accessibilityLabel(OutsideWords.liveWords)
        .accessibilityValue(words.text)
        .accessibilityHidden(words.text.isEmpty)
    }

    private var text: Text {
        let settled = Text(words.settled).foregroundStyle(Palette.text)
        let open = Text(words.open).foregroundStyle(Palette.muted)
        guard isLive, !words.text.isEmpty else { return Text("\(settled)\(open)") }
        let height = min(size, 53) * 0.95
        let caret = Text(Image(size: CGSize(width: 6, height: height)) { context in
            context.fill(
                Path(roundedRect: CGRect(x: 3, y: 0, width: 3, height: height), cornerRadius: 1.5),
                with: .color(Palette.accent))
        }).baselineOffset(-height * 0.14)
        return Text("\(settled)\(open)\(caret)")
    }
}

/// Violet from edge to edge: the microphone is open.
struct HandoffBar: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let listener: Listener
    let stop: () -> Void
    let cancel: () -> Void

    var body: some View {
        HStack(spacing: 14) {
            Button(action: cancel) {
                Image(systemName: "xmark").font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(Palette.onAccent)
                    .frame(width: 50, height: 50)
                    .background(Tokens.Colors.liveControl.color, in: .circle)
            }
            .accessibilityLabel(OutsideWords.cancel)
            .accessibilityHint(OutsideWords.cancelHint)
            WaveformView(
                session: listener, style: reduceMotion ? .still(count: 12) : .moving,
                isRunning: listener.phase == .listening)
                .foregroundStyle(Palette.onAccent)
                .frame(height: 40)
            Button(action: stop) {
                RoundedRectangle(cornerRadius: 5).fill(Palette.accent)
                    .frame(width: 17, height: 17)
                    .frame(width: 50, height: 50)
                    .background(Palette.onAccent, in: .circle)
            }
            .accessibilityLabel(OutsideWords.stop)
            .accessibilitySortPriority(1)
        }
        .buttonStyle(PressedStyle())
        .padding(6)
        .frame(height: Tokens.Size.appBar)
        .glassEffect(.regular.tint(Palette.accent).interactive(), in: .capsule)
    }
}

/// A plain button that gives a little under the finger.
struct PressedStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(.circle)
            .scaleEffect(configuration.isPressed ? Tokens.Motion.pressedScale : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

struct CopyButton: View {
    let text: String
    @State private var isCopied = false

    var body: some View {
        Button {
            isCopied = Phone.copy(text)
        } label: {
            Label(isCopied ? OutsideWords.copied : OutsideWords.copy, systemImage: isCopied ? "checkmark" : "doc.on.doc")
                .contentTransition(.symbolEffect(.replace))
                .font(.headline).foregroundStyle(Palette.text)
                .frame(maxWidth: .infinity, minHeight: Tokens.Size.appBar)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .capsule)
        .task(id: isCopied) {
            guard isCopied else { return }
            try? await Task.sleep(for: .seconds(Tokens.Seconds.confirmation))
            isCopied = false
        }
    }
}
