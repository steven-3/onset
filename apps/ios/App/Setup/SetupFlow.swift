import SwiftUI

/// Setup: one thing at a time, with the way forward always in the same place.
struct SetupFlow: View {
    let setup: SetupProgress
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            step
                .id(setup.step)
                .transition(move)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .safeAreaInset(edge: .top, spacing: 0) {
            header.padding(.bottom, 10).background { Fade(edge: .bottom).ignoresSafeArea() }
        }
        .background(Palette.canvas.ignoresSafeArea())
        .animation(Moves.grow(reduceMotion), value: setup.step)
    }

    @ViewBuilder private var step: some View {
        switch setup.step {
        case .welcome: WelcomeStep(setup: setup)
        case .microphone: MicrophoneStep(setup: setup)
        case .speech: SpeechStep(setup: setup)
        case .keyboard: KeyboardStep(setup: setup)
        case .practice: PracticeStep(setup: setup)
        }
    }

    private var move: AnyTransition {
        guard !reduceMotion else { return .opacity }
        let (from, to): (CGFloat, CGFloat) = setup.isForward ? (60, -60) : (-60, 60)
        return .asymmetric(
            insertion: .offset(x: from).combined(with: .opacity),
            removal: .offset(x: to).combined(with: .opacity))
    }

    private var header: some View {
        ZStack {
            if !setup.isSingle { segments }
            HStack {
                if setup.canGoBack {
                    Button(setup.isSingle ? "Close" : "Back", systemImage: setup.isSingle ? "xmark" : "chevron.left") { setup.back() }
                        .labelStyle(.iconOnly)
                        .font(.system(size: 19, weight: .medium))
                        .foregroundStyle(Palette.text)
                        .frame(width: 44, height: 44)
                        .contentShape(.circle)
                        .buttonStyle(ShrinkStyle())
                        .onsetGlass(in: .circle)
                        .transition(.opacity)
                }
                Spacer()
            }
        }
        .frame(minHeight: 44)
        .padding(.horizontal, 16)
    }

    private var segments: some View {
        HStack(spacing: 6) {
            ForEach(SetupStep.allCases, id: \.self) { step in
                Capsule()
                    .fill(step.rawValue <= setup.step.rawValue ? Palette.text : Palette.cardButton)
                    .frame(width: 24, height: 5)
            }
        }
        .accessibilityElement()
        .accessibilityLabel("Step \(setup.step.rawValue + 1) of \(SetupStep.allCases.count)")
    }
}

/// The page fades out under the header and the buttons instead of being cut by them.
private struct Fade: View {
    let edge: VerticalEdge

    var body: some View {
        let isTop = edge == .top
        LinearGradient(
            stops: [.init(color: Palette.canvas.opacity(0), location: 0), .init(color: Palette.canvas, location: 0.2)],
            startPoint: isTop ? .top : .bottom, endPoint: isTop ? .bottom : .top)
    }
}

struct SetupChoice {
    let title: String
    let action: () -> Void
}

/// The page of one step: what it says in the middle, one violet button at the bottom.
struct SetupPage<Content: View>: View {
    let title: String
    let message: String
    let button: String
    let action: () -> Void
    /// The quieter way on, under the button.
    var second: SetupChoice?
    @ViewBuilder var content: Content
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.verticalSizeClass) private var height

    var body: some View {
        // With large text or on a low screen the buttons would cover the page, so they end it.
        let isPinned = !typeSize.isAccessibilitySize && height != .compact
        ScrollView {
            VStack(spacing: 20) {
                VStack(spacing: 8) {
                    Image("Logo").resizable().scaledToFit().frame(width: 64, height: 64)
                        .padding(.bottom, 6)
                        .accessibilityHidden(true)
                    Text(title)
                        .scaledFont(30, line: 37, weight: .bold)
                        .foregroundStyle(Palette.text)
                        .accessibilityAddTraits(.isHeader)
                    Text(message).font(.body).foregroundStyle(Palette.muted)
                }
                .multilineTextAlignment(.center)
                content
                if !isPinned { buttons.padding(.horizontal, -24) }
            }
            .frame(maxWidth: 520)
            .padding(.horizontal, 24)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity)
        }
        .scrollBounceBehavior(.basedOnSize)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if isPinned { buttons.padding(.top, 14).background { Fade(edge: .top).ignoresSafeArea() } }
        }
    }

    private var buttons: some View {
        VStack(spacing: 4) {
            Button(action: action) {
                Text(button)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(Palette.onAccent)
                    .contentTransition(.opacity)
                    .frame(maxWidth: .infinity, minHeight: 52)
                    .contentShape(.capsule)
            }
            .buttonStyle(ShrinkStyle())
            .onsetGlass(violet: true)
            Button(second?.title ?? "") { second?.action() }
                .font(.body)
                .foregroundStyle(Palette.text)
                .frame(minHeight: 44)
                .buttonStyle(ShrinkStyle())
                .opacity(second == nil ? 0 : 1)
                .disabled(second == nil)
                .accessibilityHidden(second == nil)
        }
        .frame(maxWidth: 472)
        .padding(.horizontal, 24)
        .padding(.bottom, 2)
    }
}

extension SetupPage where Content == EmptyView {
    init(title: String, message: String, button: String, action: @escaping () -> Void, second: SetupChoice? = nil) {
        self.init(title: title, message: message, button: button, action: action, second: second) { EmptyView() }
    }
}

/// A line with a symbol that explains why.
struct SetupReason: View {
    let symbol: String
    let title: String
    let text: String
    @ScaledMetric(relativeTo: .subheadline) private var column = 28

    var body: some View {
        HStack(alignment: .top, spacing: 14) {
            Image(systemName: symbol).font(.title3).foregroundStyle(Palette.text).frame(width: column)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(Palette.text)
                Text(text).font(.subheadline).foregroundStyle(Palette.muted)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 6)
        .accessibilityElement(children: .combine)
    }
}
