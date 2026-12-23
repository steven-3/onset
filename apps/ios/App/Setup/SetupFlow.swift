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
        .safeAreaBar(edge: .top) { header.padding(.bottom, Tokens.Space.small) }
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
        let (from, to): (CGFloat, CGFloat) = setup.isForward
            ? (Tokens.Space.group, -Tokens.Space.group) : (-Tokens.Space.group, Tokens.Space.group)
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
                        .buttonStyle(.floating)
                        .transition(.opacity)
                }
                Spacer()
            }
        }
        .frame(minHeight: Tokens.Size.touch)
        .padding(.horizontal, Tokens.Space.row)
        .clearsTopEdge()
    }

    private var segments: some View {
        HStack(spacing: Tokens.Space.tight) {
            ForEach(SetupStep.allCases, id: \.self) { step in
                Capsule()
                    .fill(step.rawValue <= setup.step.rawValue ? Palette.text : Palette.edge)
                    .frame(width: Tokens.Space.section, height: Tokens.Space.unit)
            }
        }
        .accessibilityElement()
        .accessibilityLabel("Step \(setup.step.rawValue + 1) of \(SetupStep.allCases.count)")
    }
}

struct SetupChoice {
    let title: String
    let action: () -> Void
}

/// The page of one step: what it says in the middle, one main button at the bottom.
struct SetupPage<Content: View>: View {
    let title: String
    let message: String
    let button: String
    let action: () -> Void
    /// The quieter way on, under the button.
    var second: SetupChoice?
    var showsLogo = false
    @ViewBuilder var content: Content
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.verticalSizeClass) private var height

    var body: some View {
        // With large text or on a low screen the buttons would cover the page, so they end it.
        let isPinned = !typeSize.isAccessibilitySize && height != .compact
        ScrollView {
            VStack(spacing: Tokens.Space.section) {
                if showsLogo {
                    Image("Logo").resizable().scaledToFit()
                        .frame(width: Tokens.Size.appBar, height: Tokens.Size.appBar)
                        .accessibilityHidden(true)
                }
                SetupTitle(title: title, message: message)
                content
                if !isPinned { buttons }
            }
            .setupMargins()
        }
        .defaultScrollAnchor(.center, for: .alignment)
        .scrollBounceBehavior(.basedOnSize)
        .safeAreaBar(edge: .bottom) { if isPinned { buttons.setupMargins() } }
    }

    private var buttons: some View {
        VStack(spacing: Tokens.Space.unit) {
            Button(action: action) { Text(button).contentTransition(.opacity) }
                .buttonStyle(.main)
            if let second {
                Button(second.title, action: second.action).buttonStyle(.quiet).transition(.opacity)
            } else {
                // The main button stands in the same place on every step.
                Color.clear.frame(height: Tokens.Size.touch)
            }
        }
    }
}

extension SetupPage where Content == EmptyView {
    init(
        title: String, message: String, button: String, action: @escaping () -> Void, second: SetupChoice? = nil,
        showsLogo: Bool = false
    ) {
        self.init(
            title: title, message: message, button: button, action: action, second: second, showsLogo: showsLogo
        ) { EmptyView() }
    }
}

struct SetupTitle: View {
    let title: String
    let message: String

    var body: some View {
        VStack(spacing: Tokens.Space.small) {
            Text(title)
                .font(.pageTitle)
                .foregroundStyle(Palette.text)
                .contentTransition(.opacity)
                .accessibilityAddTraits(.isHeader)
            Text(message).font(.words).foregroundStyle(Palette.secondary)
        }
        .multilineTextAlignment(.center)
    }
}

/// The line between two rows of a card that is not a list.
struct CardDivider: View {
    var body: some View {
        Palette.divider.frame(height: Tokens.Space.hairline).padding(.horizontal, Tokens.Space.row)
    }
}

extension View {
    /// The width and the margins of a setup page.
    func setupMargins() -> some View {
        frame(maxWidth: Tokens.Size.readableWidth)
            .padding(.horizontal, Tokens.Space.section)
            .padding(.vertical, Tokens.Space.gap)
            .frame(maxWidth: .infinity)
    }

    /// A card on a page that is not a list.
    func setupCard() -> some View { background(Palette.panel, in: .rect(cornerRadius: Tokens.Size.cardRadius)) }
}
