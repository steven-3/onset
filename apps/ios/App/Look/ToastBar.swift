import SwiftUI

/// Shows the app’s toast above the tab bar.
private struct ToastBar: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content.overlay(alignment: .bottom) {
            ZStack {
                if let toast = model.toast {
                    bar(toast)
                        .id(toast.id)
                        .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
                }
            }
            .animation(Moves.change(reduceMotion), value: model.toast?.id)
        }
    }

    private func bar(_ toast: Toast) -> some View {
        let (title, button) = switch toast.kind {
        case .noteCopied: (said.copiedToClipboard, said.whatYouSaid)
        case .noteInterrupted: ("Interrupted", said.whatYouSaid)
        case .noteAsSpoken: ("As you said it", "Undo")
        case .cancelled: (said.cancelled, "Restore")
        case .dictationDeleted: ("Dictation deleted", "Undo")
        case .wordDeleted: ("Word deleted", "Undo")
        case .noteDeleted: ("Note deleted", "Undo")
        }
        return HStack(spacing: Tokens.Space.gap) {
            Text(title)
                .font(.button)
                .foregroundStyle(Palette.text)
            if let takeBack = toast.takeBack {
                Spacer(minLength: 0)
                Button(button) {
                    model.dismissToast()
                    withAnimation { takeBack() }
                }
                .buttonStyle(.inRow)
            }
        }
        .padding(.leading, Tokens.Space.menu)
        // Without a button it is only as wide as its words.
        .padding(.trailing, toast.takeBack == nil ? Tokens.Space.menu : Tokens.Space.small)
        .padding(.vertical, Tokens.Space.small)
        .frame(minHeight: Tokens.Size.touch)
        .glassEffect(.regular.interactive(), in: .capsule)
        .frame(maxWidth: Tokens.Size.readableWidth)
        .padding(.horizontal, Tokens.Size.appMargin)
        .padding(.bottom, Tokens.Space.gap)
        .onAppear { AccessibilityNotification.Announcement(toast.takeBack == nil ? title : "\(title). \(button)").post() }
    }
}

extension View {
    func toastBar() -> some View { modifier(ToastBar()) }
}
