import SwiftUI

/// The bar at the bottom of the talk screen. It starts as the round Dictate button of the tab bar,
/// stretches over the width while the microphone is open, and goes back when the text is ready.
struct TalkScreenBar: View {
    /// False while the screen comes and goes: then the bar is the button it grew from.
    let isGrown: Bool
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.openURL) private var openURL
    @State private var width: CGFloat = 0
    @Namespace private var glass

    private enum Content: Equatable { case button, listening, finishing, problem(ListeningProblem) }

    private var talk: AppTalk { model.talk }
    private var content: Content {
        // Until the width is known there is nothing to grow to.
        if !isGrown || width == 0 { return .button }
        if let problem = talk.problem { return .problem(problem) }
        if talk.outcome != nil { return .button }
        return talk.session.phase == .finishing ? .finishing : .listening
    }
    private var full: CGFloat { max(Tokens.Size.appBar, width) }
    private var isResult: Bool { isGrown && talk.outcome != nil }

    var body: some View {
        let content = content
        let isButton = content == .button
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
                    .clipShape(.rect(cornerRadius: Tokens.Size.appBar / 2))
                    .onsetGlass(violet: content == .listening || isButton, in: .rect(cornerRadius: Tokens.Size.appBar / 2))
                    .glassEffectID("talk", in: glass)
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
                    .foregroundStyle(Palette.onAccent)
                    .frame(width: Tokens.Size.appBar, height: Tokens.Size.appBar)
                    .contentShape(.circle)
            }
            .buttonStyle(ShrinkStyle())
            .accessibilityLabel("Dictate")
            .transition(.opacity)
        case .listening:
            ListeningControls().frame(width: full).transition(.opacity)
        case .finishing:
            Finishing().frame(width: full).transition(.opacity)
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

private struct ListeningControls: View {
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isSlow = false

    var body: some View {
        let session = model.talk.session
        HStack(spacing: 0) {
            Button { model.cancelDictation() } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 20, weight: .medium))
                    .foregroundStyle(Palette.onAccent)
                    .frame(width: 50, height: 50)
                    .background(Palette.liveControl, in: .circle)
                    .contentShape(Circle().inset(by: -6))
            }
            .accessibilityLabel("Cancel")
            .accessibilityHint("Removes these words. You can restore them")
            .accessibilitySortPriority(1)

            ZStack {
                if session.phase != .starting {
                    WaveformView(
                        session: session, style: reduceMotion ? .still(count: 12) : .moving,
                        isRunning: session.phase == .listening)
                        .foregroundStyle(Palette.onAccent)
                        .frame(height: 40)
                        .transition(.opacity)
                } else if isSlow {
                    Text("Starting…").font(.body.weight(.medium)).foregroundStyle(Palette.onAccent)
                        .minimumScaleFactor(0.6).lineLimit(1)
                        .transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity, minHeight: 50)
            .padding(.horizontal, 16)

            Button { model.talk.stop() } label: {
                RoundedRectangle(cornerRadius: 5)
                    .fill(Palette.accent)
                    .frame(width: 17, height: 17)
                    .frame(width: 50, height: 50)
                    .background(Palette.onAccent, in: .circle)
                    .contentShape(Circle().inset(by: -6))
            }
            .accessibilityLabel("Stop")
            .accessibilityValue(Duration.seconds(session.seconds.rounded(.down)).formatted(.units(allowed: [.minutes, .seconds], width: .wide)))
            .accessibilitySortPriority(2)
        }
        .buttonStyle(ShrinkStyle())
        .padding(6)
        .animation(Moves.text, value: session.phase)
        .animation(Moves.text, value: isSlow)
        .task {
            try? await Task.sleep(for: .seconds(Tokens.Seconds.slowStart))
            if !Task.isCancelled { isSlow = true }
        }
    }
}

private struct Finishing: View {
    @State private var isSlow = false

    var body: some View {
        HStack(spacing: 10) {
            MarkShape(opening: 0).fill(Palette.text).frame(width: 17.4, height: 18).accessibilityHidden(true)
            if isSlow { Text(said.rewriting).font(.body.weight(.medium)).foregroundStyle(Palette.text) }
        }
        .frame(maxWidth: .infinity)
        .animation(Moves.text, value: isSlow)
        .task {
            try? await Task.sleep(for: .milliseconds(150))
            if !Task.isCancelled { isSlow = true }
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
                    Text(notice.title).font(.subheadline.weight(.semibold)).foregroundStyle(Palette.text)
                    Text(notice.line).font(.footnote).foregroundStyle(Palette.muted)
                }
                .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
            Button(action: act) {
                Text(notice.button).font(.subheadline.weight(.semibold)).foregroundStyle(Palette.onAccent)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 4)
                    .frame(maxWidth: isLarge ? .infinity : nil, minHeight: 40)
                    .background(Palette.accent, in: .rect(cornerRadius: 20))
            }
            .buttonStyle(ShrinkStyle())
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
                Button { withAnimation(Moves.text) { model.talk.toggleOriginal() } } label: {
                    label(outcome.showsOriginal ? "Cleaned" : "Original", "arrow.left.arrow.right")
                }
                .buttonStyle(ShrinkStyle())
                .accessibilityHint(outcome.showsOriginal ? "Shows the text Onset wrote" : "Shows your exact words")
                ShareLink(item: outcome.shown) { label("Share", "square.and.arrow.up") }
                    .buttonStyle(ShrinkStyle())
            }
        }
    }

    private func label(_ title: String, _ symbol: String) -> some View {
        ViewThatFits(in: .horizontal) {
            Label(title, systemImage: symbol).labelStyle(TightLabel(spacing: 8)).fixedSize()
            Image(systemName: symbol).accessibilityLabel(title)
        }
        .font(.body.weight(.semibold))
        .foregroundStyle(Palette.text)
        .frame(maxWidth: .infinity)
        .frame(height: Tokens.Size.appBar)
        .contentShape(.capsule)
        .onsetGlass()
        // The bar keeps its height. A long press shows the word large.
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .accessibilityShowsLargeContentViewer { Label(title, systemImage: symbol) }
    }
}
