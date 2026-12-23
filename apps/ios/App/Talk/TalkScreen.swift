import SwiftUI

/// The taps in the hand while dictating.
private struct TalkFeel: ViewModifier {
    let talk: AppTalk

    func body(content: Content) -> some View {
        content
            .sensoryFeedback(trigger: talk.session.phase) { (_, phase) -> SensoryFeedback? in
                switch phase {
                case .listening: .impact(weight: .medium, intensity: 0.8)
                case .finishing: .impact(weight: .light)
                default: nil
                }
            }
            .sensoryFeedback(.success, trigger: talk.outcome?.dictation.id) { $1 != nil }
            .sensoryFeedback(.warning, trigger: talk.problem) { $1 != nil }
    }
}

/// Dictating in the app, and the text it ends with. One screen, so the words stay where they are
/// when the clean text takes their place.
struct TalkScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.isTalkGrown) private var isGrown
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver

    private var talk: AppTalk { model.talk }

    var body: some View {
        words
            .safeAreaInset(edge: .bottom, spacing: talk.outcome == nil ? 37 : 24) { bottom }
            .ignoresSafeArea(.container, edges: .bottom)
            .background { Palette.canvas.ignoresSafeArea() }
            .overlay(alignment: .top) { top }
            .modifier(TalkFeel(talk: talk))
            .onChange(of: talk.outcome?.dictation.id) { announce() }
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.magicTap) { talk.session.isActive ? talk.stop() : model.dictate() }
            .accessibilityAction(.escape) { talk.session.isActive ? model.cancelDictation() : talk.close() }
    }

    private var words: some View {
        ScrollView {
            Group {
                if let outcome = talk.outcome {
                    Text(outcome.shown)
                        .talkWords()
                        .textSelection(.enabled)
                        .id(outcome.shown)
                } else {
                    TalkWords(words: talk.session.words, isListening: talk.session.phase == .listening)
                }
            }
            .transition(.opacity)
            .frame(maxWidth: CardList<EmptyView>.widest)
            .padding(.horizontal, 24)
            .padding(.top, 72)
            .frame(maxWidth: .infinity)
        }
        .defaultScrollAnchor(.bottom)
        .scrollBounceBehavior(.basedOnSize)
        .scrollIndicators(.hidden)
        .mask(alignment: .top) { TopFade() }
        .offset(y: isGrown || reduceMotion ? 0 : 24)
        .animation(Moves.text, value: talk.outcome?.shown)
    }

    private var bottom: some View {
        VStack(alignment: .leading, spacing: 21) {
            if let outcome = talk.outcome, isGrown {
                CopiedLine(outcome: outcome).padding(.leading, 3).transition(.opacity)
            }
            TalkScreenBar(isGrown: isGrown)
        }
        .animation(Moves.change(reduceMotion), value: talk.outcome == nil)
        .padding(.horizontal, Tokens.Size.appMargin)
        .padding(.bottom, Tokens.Size.appMargin)
        .frame(maxWidth: .infinity)
    }

    private var top: some View {
        HStack {
            ModeMenu()
            Spacer()
            if talk.session.isActive {
                Text(Dictation.clock(talk.session.seconds))
                    .font(.body.weight(.medium).monospacedDigit())
                    .foregroundStyle(Palette.muted)
                    .padding(.trailing, 6)
                    .accessibilityHidden(true)
            } else {
                Button("Close", systemImage: "xmark") { talk.close() }
                    .labelStyle(.iconOnly)
                    .font(.system(size: 19, weight: .medium))
                    .foregroundStyle(Palette.text)
                    .frame(width: 44, height: 44)
                    .contentShape(.circle)
                    .buttonStyle(ShrinkStyle())
                    .onsetGlass(in: .circle)
            }
        }
        .frame(minHeight: 44)
        .padding(.horizontal, 16)
        .opacity(isGrown ? 1 : 0)
    }

    private func announce() {
        guard voiceOver, let outcome = talk.outcome else { return }
        let done = outcome.isCopied ? "\(said.copiedToClipboard). " : ""
        AccessibilityNotification.Announcement(done + outcome.shown).post()
    }
}

/// The ways to write, on glass at the top of the screen.
private struct ModeMenu: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let mode = Binding { model.settings.mode } set: { model.talk.choose(mode: $0) }
        Menu {
            Picker("Mode", selection: mode) {
                ForEach(AppModes.all, id: \.id) { Text($0.name).tag($0.id) }
            }
            .pickerStyle(.inline)
        } label: {
            HStack(spacing: 9) {
                MarkShape(opening: 0).fill(Palette.text).frame(width: 17.4, height: 18)
                Text(AppModes.name(mode.wrappedValue)).font(.body.weight(.semibold)).foregroundStyle(Palette.text)
                Image(systemName: "chevron.up.chevron.down").font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Palette.muted)
            }
            .padding(.horizontal, 15)
            .frame(minHeight: 44)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .onsetGlass()
        .accessibilityLabel("Mode")
        .accessibilityValue(AppModes.name(mode.wrappedValue))
        .accessibilityHint("Opens the list of modes")
    }
}

private struct CopiedLine: View {
    let outcome: AppTalk.Outcome
    @Environment(AppModel.self) private var model

    var body: some View {
        HStack(spacing: 14) {
            if let note = outcome.note {
                Button("Open note", systemImage: "note.text") { model.openNote(note) }
                    .foregroundStyle(Palette.text)
            }
            if outcome.isNoteLost { Label("Note not saved", systemImage: "exclamationmark.triangle") }
            if outcome.wasInterrupted { Label("Interrupted", systemImage: "phone.down") }
            if outcome.isCopied {
                Label(said.copiedToClipboard, systemImage: "checkmark")
            } else {
                Button { model.talk.copyAgain() } label: { CardButtonLabel(title: "Copy", symbol: "doc.on.doc") }
                    .buttonStyle(ShrinkStyle())
            }
        }
        .labelStyle(TightLabel(spacing: 7))
        .font(.subheadline.weight(.medium))
        .foregroundStyle(Palette.muted)
    }
}

/// The words fade out before they reach the buttons at the top.
private struct TopFade: View {
    var body: some View {
        VStack(spacing: 0) {
            Color.clear.frame(height: 40)
            LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom).frame(height: 90)
            Color.black
        }
    }
}

extension EnvironmentValues {
    /// False while the talk screen comes and goes.
    @Entry var isTalkGrown = true
}

/// The Dictate button of the tab bar grows into the bar, and the screen fades in around it.
struct TalkTransition: Transition {
    func body(content: Content, phase: TransitionPhase) -> some View {
        content
            .environment(\.isTalkGrown, phase.isIdentity)
            .opacity(phase.isIdentity ? 1 : 0)
    }
}
