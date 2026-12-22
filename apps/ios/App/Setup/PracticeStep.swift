import SwiftUI

/// A real text field with the Onset keyboard. The keyboard reports the moves it saw, and each one
/// gets its check.
struct PracticeStep: View {
    let setup: SetupProgress
    @Environment(AppModel.self) private var model
    @State private var text = ""
    @State private var hasSpoken = false
    @FocusState private var isWriting: Bool

    var body: some View {
        let settings = model.settings
        ScrollView {
            VStack(spacing: 16) {
                VStack(spacing: 6) {
                    Text(hasSpoken ? "That’s it." : "Try it")
                        .scaledFont(30, line: 37, weight: .bold)
                        .foregroundStyle(Palette.text)
                        .contentTransition(.opacity)
                        .accessibilityAddTraits(.isHeader)
                    Text(hasSpoken ? "Now the rest, if you like." : "Tap Dictate and say something.")
                        .font(.body).foregroundStyle(Palette.muted)
                }
                .multilineTextAlignment(.center)

                TextField("Your words appear here", text: $text, axis: .vertical)
                    .font(.title3)
                    .foregroundStyle(Palette.text)
                    .tint(Palette.accent)
                    .lineLimit(2...5)
                    .focused($isWriting)
                    .padding(16)
                    .background(Palette.panel, in: .rect(cornerRadius: Tokens.Size.cardRadius))

                if !setup.isKeyboardOn {
                    Label("Hold the globe key, then choose Onset.", systemImage: "globe")
                        .labelStyle(TightLabel(spacing: 8))
                        .font(.subheadline)
                        .foregroundStyle(Palette.text)
                        .transition(.opacity)
                }
                if hasSpoken {
                    VStack(spacing: 0) {
                        move(.hold, "Hold Dictate while you talk, then lift")
                        move(.cancel, "Hold, then slide left to cancel")
                        move(.undo, "Tap Undo to get your exact words")
                    }
                    .padding(.vertical, 6)
                    .background(Palette.panel, in: .rect(cornerRadius: Tokens.Size.cardRadius))
                    .transition(.opacity)
                }
                Button { setup.next() } label: {
                    Text(hasSpoken ? "Done" : "Not now")
                        .font(.body.weight(hasSpoken ? .semibold : .regular))
                        .foregroundStyle(hasSpoken ? Palette.onAccent : Palette.text)
                        .frame(maxWidth: hasSpoken ? .infinity : nil, minHeight: hasSpoken ? 52 : 44)
                        .background { if hasSpoken { Capsule().fill(Palette.accent) } }
                        .contentShape(.capsule)
                }
                .buttonStyle(ShrinkStyle())
            }
            .frame(maxWidth: 520)
            .padding(.horizontal, 24)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity)
        }
        .scrollBounceBehavior(.basedOnSize)
        .scrollDismissesKeyboard(.never)
        .animation(Moves.text, value: hasSpoken)
        .animation(Moves.text, value: settings.practiced)
        .sensoryFeedback(.success, trigger: hasSpoken) { _, now in now }
        .sensoryFeedback(.success, trigger: settings.practiced) { $1.count > $0.count }
        .onAppear {
            settings.forgetPractice()
            isWriting = true
        }
        // Nobody types four letters at once.
        .onChange(of: text) { old, new in if setup.isKeyboardOn, new.count - old.count >= 4 { hasSpoken = true } }
        .onChange(of: settings.practiced) { if settings.practiced.contains(.dictate) { hasSpoken = true } }
        .task { await setup.watch() }
    }

    private func move(_ move: AppSettings.Practice, _ title: String) -> some View {
        let isDone = model.settings.practiced.contains(move)
        return HStack(spacing: 12) {
            Image(systemName: isDone ? "checkmark.circle.fill" : "circle")
                .contentTransition(.symbolEffect(.replace))
                .foregroundStyle(isDone ? Palette.text : Palette.muted)
            Text(title).foregroundStyle(Palette.text)
            Spacer(minLength: 0)
        }
        .font(.subheadline)
        .padding(.horizontal, 16)
        .frame(minHeight: 40)
        .accessibilityElement(children: .combine)
        .accessibilityValue(isDone ? "Done" : "Not yet")
    }
}
