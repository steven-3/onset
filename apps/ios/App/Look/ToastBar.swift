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
        let (title, symbol, button) = switch toast.kind {
        case .cancelled: (said.cancelled, "xmark", "Restore")
        case .dictationDeleted: ("Dictation deleted", "trash", "Undo")
        case .wordDeleted: ("Word deleted", "trash", "Undo")
        case .noteDeleted: ("Note deleted", "trash", "Undo")
        }
        return HStack(spacing: Tokens.Space.gap) {
            Label(title, systemImage: symbol)
                .font(.button)
                .foregroundStyle(Palette.text)
            Spacer(minLength: 0)
            Button(button) {
                model.dismissToast()
                withAnimation { toast.takeBack() }
            }
            .buttonStyle(.inRow)
        }
        .padding(.leading, Tokens.Space.menu)
        .padding(.trailing, Tokens.Space.small)
        .padding(.vertical, Tokens.Space.small)
        .glassEffect(.regular.interactive(), in: .capsule)
        .frame(maxWidth: Tokens.Size.readableWidth)
        .padding(.horizontal, Tokens.Size.appMargin)
        .padding(.bottom, Tokens.Space.gap)
        .onAppear { AccessibilityNotification.Announcement("\(title). \(button)").post() }
    }
}

extension View {
    func toastBar() -> some View { modifier(ToastBar()) }
}
