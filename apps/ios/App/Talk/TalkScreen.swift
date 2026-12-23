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
            .safeAreaInset(edge: .bottom, spacing: Tokens.Space.section) { bottom }
            .safeAreaInset(edge: .top, spacing: 0) { top }
            .ignoresSafeArea(.container, edges: .bottom)
            .background { Palette.canvas.ignoresSafeArea() }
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
            .frame(maxWidth: Tokens.Size.readableWidth)
            .padding([.horizontal, .top], Tokens.Space.section)
            .frame(maxWidth: .infinity)
        }
        .defaultScrollAnchor(.bottom)
        .scrollBounceBehavior(.basedOnSize)
        .scrollIndicators(.hidden)
        .fadesAtTop()
        .offset(y: isGrown || reduceMotion ? 0 : Tokens.Space.section)
        .animation(Moves.change, value: talk.outcome?.shown)
    }

    private var bottom: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.row) {
            if let outcome = talk.outcome, isGrown {
                CopiedLine(outcome: outcome).padding(.leading, Tokens.Space.unit).transition(.opacity)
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
            if !talk.session.isActive {
                Button("Close", systemImage: "xmark") { talk.close() }
                    .buttonStyle(.floating)
            }
        }
        .frame(minHeight: Tokens.Size.touch)
        .padding(.horizontal, Tokens.Space.row)
        .padding(.bottom, Tokens.Space.small)
        .clearsTopEdge()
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
            HStack(spacing: Tokens.Space.small) {
                Text(AppModes.name(mode.wrappedValue)).font(.name).foregroundStyle(Palette.text)
                Image(systemName: "chevron.up.chevron.down").font(.help.weight(.semibold))
                    .foregroundStyle(Palette.muted)
            }
            .padding(.horizontal, Tokens.Space.row)
            .frame(minHeight: Tokens.Size.touch)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .capsule)
        .accessibilityLabel("Mode")
        .accessibilityValue(AppModes.name(mode.wrappedValue))
        .accessibilityHint("Opens the list of modes")
    }
}

private struct CopiedLine: View {
    let outcome: AppTalk.Outcome
    @Environment(AppModel.self) private var model

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: Tokens.Space.row) { parts }
            VStack(alignment: .leading, spacing: Tokens.Space.row) { parts }
        }
        .font(.button)
        .foregroundStyle(Palette.muted)
    }

    @ViewBuilder private var parts: some View {
        if let note = outcome.note {
            Button { model.openNote(note) } label: {
                Label("Open note", systemImage: "note.text")
                    .foregroundStyle(Palette.text)
                    .contentShape(Rectangle().inset(by: -Tokens.Space.gap))
            }
            .buttonStyle(PressStyle())
        }
        if outcome.isNoteLost { Label("Note not saved", systemImage: "exclamationmark.triangle").foregroundStyle(Palette.warning) }
        if outcome.wasInterrupted { Label("Interrupted", systemImage: "phone.down") }
        if outcome.isCopied {
            ReadyLabel(said.copiedToClipboard)
        } else {
            Button(said.copy, systemImage: "doc.on.doc") { model.talk.copyAgain() }.buttonStyle(.inRow)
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
