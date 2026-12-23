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
            VStack(spacing: Tokens.Space.row) {
                SetupTitle(
                    title: hasSpoken ? "That’s it." : "Try it",
                    message: hasSpoken ? "Now the rest, if you like." : "Tap Dictate and say something.")

                TextField("Your words appear here", text: $text, axis: .vertical)
                    .font(.words)
                    .foregroundStyle(Palette.text)
                    .lineLimit(2...5)
                    .focused($isWriting)
                    .padding(Tokens.Space.row)
                    .setupCard()

                if !setup.isKeyboardOn {
                    Label("Hold the globe key, then choose Onset.", systemImage: "globe")
                        .font(.help)
                        .foregroundStyle(Palette.muted)
                        .transition(.opacity)
                }
                if hasSpoken {
                    VStack(spacing: 0) {
                        move(.hold, "Hold Dictate while you talk, then lift")
                        move(.cancel, "Hold, then slide left to cancel")
                        move(.undo, "Tap Undo to get your exact words")
                    }
                    .padding(.vertical, Tokens.Space.unit)
                    .setupCard()
                    .transition(.opacity)
                    Button("Done") { setup.next() }.buttonStyle(.main)
                } else {
                    Button("Not now") { setup.next() }.buttonStyle(.quiet)
                }
            }
            .setupMargins()
        }
        .scrollBounceBehavior(.basedOnSize)
        .scrollDismissesKeyboard(.never)
        .animation(Moves.change, value: hasSpoken)
        .animation(Moves.change, value: settings.practiced)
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

    private func move(_ move: Practice, _ title: String) -> some View {
        let isDone = model.settings.practiced.contains(move)
        return HStack(spacing: Tokens.Space.gap) {
            Image(systemName: isDone ? "checkmark.circle.fill" : "circle")
                .contentTransition(.symbolEffect(.replace))
                .foregroundStyle(isDone ? Palette.success : Palette.muted)
            Text(title).foregroundStyle(Palette.text)
            Spacer(minLength: 0)
        }
        .font(.words)
        .padding(.horizontal, Tokens.Space.row)
        .frame(minHeight: Tokens.Size.touch)
        .accessibilityElement(children: .combine)
        .accessibilityValue(isDone ? "Done" : "Not yet")
    }
}
