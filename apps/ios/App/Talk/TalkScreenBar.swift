import SwiftUI

/// The bar at the bottom of the talk screen. It starts as the round Dictate button of the tab bar,
/// is the recording bar while the microphone is open, and goes back when the text is ready.
struct TalkScreenBar: View {
    /// False while the screen comes and goes: then the bar is the button it grew from.
    let isGrown: Bool
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.openURL) private var openURL
    @State private var width: CGFloat = 0

    private enum Content: Equatable { case button, recording, problem(ListeningProblem) }

    private var talk: AppTalk { model.talk }
    private var content: Content {
        // Until the width is known there is nothing to grow to.
        if !isGrown || width == 0 { return .button }
        if let problem = talk.problem { return .problem(problem) }
        return talk.outcome == nil ? .recording : .button
    }
    private var full: CGFloat { max(Tokens.Size.appBar, width) }
    private var isResult: Bool { isGrown && talk.outcome != nil }

    var body: some View {
        let content = content
        let isButton = content == .button
        let shape = RoundedRectangle(cornerRadius: Tokens.Size.appBar / 2)
        GlassEffectContainer(spacing: 8) {
            ZStack(alignment: .bottomTrailing) {
                if isResult {
                    ResultButtons()
                        .padding(.trailing, Tokens.Size.appBar + 8)
                        .transition(.opacity)
                }
                // One piece that changes its width: without the stack around it each content would
                // bring a bar of its own. The content is laid out at full width from the start, so
                // Stop appears where the microphone was and the rest is uncovered as the bar grows.
                ZStack(alignment: .trailing) { piece(content) }
                    .frame(minHeight: Tokens.Size.appBar)
                    .frame(width: isButton ? Tokens.Size.appBar : full, alignment: .trailing)
                    .recordingBar(isOn: !isButton, in: shape)
                    .background(Palette.action, in: shape)
                    .clipShape(shape)
            }
            // Without a minimum the bar would hold the width it is measured by, and never shrink.
            .frame(minWidth: 0, maxWidth: .infinity, alignment: .bottomTrailing)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        // As wide as the waveform has sound to show.
        .frame(maxWidth: 440)
        .animation(Moves.grow(reduceMotion), value: isGrown)
        .animation(Moves.change(reduceMotion), value: content)
    }

    @ViewBuilder private func piece(_ content: Content) -> some View {
        switch content {
        case .button:
            Button { model.dictate() } label: {
                Image(systemName: "mic.fill")
                    .font(.system(size: 28))
                    .foregroundStyle(Palette.onAction)
                    .frame(width: Tokens.Size.appBar, height: Tokens.Size.appBar)
                    .contentShape(.circle)
            }
            .buttonStyle(PressStyle())
            .accessibilityLabel("Dictate")
            .transition(.opacity)
        case .recording:
            RecordingControls().frame(width: full).transition(.opacity)
        case .problem(let problem):
            let notice = TalkNotice(problem, language: SpeechLanguage.name(model.speech.chosen))
            NoticeContent(notice: notice) { act(on: notice.action) }
                .frame(width: full).transition(.opacity)
        }
    }

    private func act(on action: TalkNotice.Action) {
        switch action {
        case .dictate: model.dictate()
        case .openSettings: openURL(URL(string: UIApplication.openSettingsURLString)!)
        case .download:
            talk.close()
            model.openSetup(at: .speech)
        }
    }
}

/// Listening, and the same bar while the words are rewritten: the waveform settles in its place.
private struct RecordingControls: View {
    @Environment(AppModel.self) private var model
    /// Opening, or finishing, has taken long enough to be named.
    @State private var slowWhileFinishing: Bool?

    var body: some View {
        let session = model.talk.session
        let isFinishing = session.phase == .finishing
        let isSlow = slowWhileFinishing == isFinishing
        HStack(spacing: Tokens.Space.row) {
            if !isFinishing {
                Button { model.cancelDictation() } label: {
                    RecordingButtonLabel(kind: .cancel, size: Tokens.Size.appBarControl)
                        .contentShape(Circle().inset(by: -Tokens.Space.tight))
                }
                .accessibilityLabel("Cancel")
                .accessibilityHint("Removes these words. You can restore them")
                .accessibilitySortPriority(1)
                .transition(.opacity)
            }
            ZStack {
                if session.phase == .starting, isSlow {
                    Text("Starting…").font(.name).foregroundStyle(Palette.barText)
                        .minimumScaleFactor(0.6).lineLimit(1)
                        .transition(.opacity)
                } else {
                    RecordingWave(
                        session: session,
                        microphone: isFinishing ? .closed : session.phase == .listening ? .open : .opening)
                        .frame(height: Tokens.Wave.waveformMax)
                        .transition(.opacity)
                }
            }
            .frame(maxWidth: isFinishing && isSlow ? Tokens.Size.settledWave : .infinity, minHeight: Tokens.Size.appBarControl)
            .padding(.leading, isFinishing ? Tokens.Space.row : 0)
            if isFinishing {
                if isSlow {
                    Text(said.rewriting).font(.name).foregroundStyle(Palette.barText)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .transition(.opacity)
                }
            } else {
                Button { model.talk.stop() } label: {
                    RecordingButtonLabel(kind: .stop, size: Tokens.Size.appBarControl)
                        .contentShape(Circle().inset(by: -Tokens.Space.tight))
                }
                .accessibilityLabel("Stop")
                .accessibilityValue(Duration.seconds(session.seconds.rounded(.down)).formatted(.units(allowed: [.minutes, .seconds], width: .wide)))
                .accessibilitySortPriority(2)
                .transition(.opacity)
            }
        }
        .buttonStyle(PressStyle())
        .padding(Tokens.Space.tight)
        .animation(Moves.change, value: session.phase)
        .animation(Moves.change, value: isSlow)
        .task(id: isFinishing) {
            try? await Task.sleep(for: .seconds(isFinishing ? Tokens.Seconds.processingDelay : Tokens.Seconds.slowStart))
            if !Task.isCancelled { slowWhileFinishing = isFinishing }
        }
    }
}

private struct NoticeContent: View {
    let notice: TalkNotice
    let act: () -> Void
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let isLarge = typeSize.isAccessibilitySize
        let layout = isLarge ? AnyLayout(VStackLayout(alignment: .leading, spacing: 12)) : AnyLayout(HStackLayout(spacing: 12))
        layout {
            HStack(spacing: 12) {
                Image(systemName: notice.symbol).font(.system(size: 22)).foregroundStyle(Palette.muted)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text(notice.title).font(.button).foregroundStyle(Palette.text)
                    Text(notice.line).font(.help).foregroundStyle(Palette.muted)
                }
                .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
            Button(notice.button, action: act).buttonStyle(.mainInRow)
        }
        .padding(.leading, 16)
        .padding(.trailing, isLarge ? 16 : 11)
        .padding(.vertical, isLarge ? 16 : 11)
        .onAppear { AccessibilityNotification.Announcement("\(notice.title). \(notice.line)").post() }
    }
}

private struct ResultButtons: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        if let outcome = model.talk.outcome {
            HStack(spacing: 8) {
                Button { withAnimation(Moves.change) { model.talk.toggleOriginal() } } label: {
                    label(outcome.showsOriginal ? "Cleaned" : "Original", "arrow.left.arrow.right")
                }
                .buttonStyle(PressStyle())
                .accessibilityHint(outcome.showsOriginal ? "Shows the text Onset wrote" : "Shows your exact words")
                ShareLink(item: outcome.shown) { label("Share", "square.and.arrow.up") }
                    .buttonStyle(PressStyle())
            }
        }
    }

    private func label(_ title: String, _ symbol: String) -> some View {
        ViewThatFits(in: .horizontal) {
            Label(title, systemImage: symbol).fixedSize()
            Image(systemName: symbol).accessibilityLabel(title)
        }
        .font(.name)
        .foregroundStyle(Palette.text)
        .frame(maxWidth: .infinity)
        .frame(height: Tokens.Size.appBar)
        .contentShape(.capsule)
        .glassEffect(.regular.interactive(), in: .capsule)
        // The bar keeps its height. A long press shows the word large.
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .accessibilityShowsLargeContentViewer { Label(title, systemImage: symbol) }
    }
}
