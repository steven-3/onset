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
        return HStack(spacing: 12) {
            Label(title, systemImage: symbol)
                .labelStyle(TightLabel(spacing: 9))
                .foregroundStyle(Palette.text)
            Spacer(minLength: 0)
            Button(button) {
                model.dismissToast()
                withAnimation { toast.takeBack() }
            }
            .fontWeight(.semibold)
            .padding(.horizontal, 14)
            .frame(minHeight: 36)
            .background(Palette.restControl, in: .capsule)
            .contentShape(Rectangle().inset(by: -6))
            .buttonStyle(ShrinkStyle())
        }
        .font(.subheadline.weight(.medium))
        .foregroundStyle(Palette.text)
        .padding(.leading, 18)
        .padding(.trailing, 6)
        .padding(.vertical, 6)
        .onsetGlass()
        .frame(maxWidth: 480)
        .padding(.horizontal, Tokens.Size.appMargin)
        .padding(.bottom, 12)
        .onAppear { AccessibilityNotification.Announcement("\(title). \(button)").post() }
    }
}

extension View {
    func toastBar() -> some View { modifier(ToastBar()) }
}
