import SwiftUI

struct KeyboardStep: View {
    let setup: SetupProgress
    @Environment(\.openURL) private var openURL

    var body: some View {
        let canGoOn = setup.isKeyboardOn || setup.visitedSettings
        SetupPage(
            title: setup.isKeyboardOn ? "The keyboard is on" : "Turn on the keyboard",
            message: setup.isKeyboardOn
                ? "You can talk and type with it in every app."
                : "Settings opens on Onset’s page. Three taps, then come back here.",
            button: canGoOn ? "Continue" : "Open Settings",
            action: canGoOn ? setup.next : openSettings,
            second: canGoOn
                ? SetupChoice(title: "Open Settings", action: openSettings)
                : SetupChoice(title: "Not now", action: setup.finish)
        ) {
            SwitchesToTurnOn()
            VStack(spacing: 13) {
                SetupReason(
                    symbol: "mic", title: "Why Full Access",
                    text: "iOS asks for it before a keyboard can use the microphone. Without it, the keys still work.")
                SetupReason(
                    symbol: "lock", title: "What stays here",
                    text: "Speech becomes text on this iPhone. Onset never sends what you type. iOS shows its warning for every keyboard.")
            }
        }
        .task { await setup.watch() }
    }

    private func openSettings() {
        setup.leaveForSettings()
        openURL(URL(string: UIApplication.openSettingsURLString)!)
    }
}

/// The rows of Onset’s page in Settings, in the order they are tapped. The switches turn on one
/// after the other when the step appears.
private struct SwitchesToTurnOn: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var turnedOn = 0

    var body: some View {
        VStack(spacing: 0) {
            row(1, "Keyboards") {
                Image(systemName: "chevron.right").font(.subheadline.weight(.semibold)).foregroundStyle(Palette.muted)
            }
            line
            row(2, "Onset") { toggle(1) }
            line
            row(3, "Allow Full Access") { toggle(2) }
        }
        .background(Palette.panel, in: .rect(cornerRadius: Tokens.Size.cardRadius))
        // A picture of Settings. The text around it grows further.
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .accessibilityElement()
        .accessibilityLabel("1, tap Keyboards. 2, turn on Onset. 3, turn on Allow Full Access.")
        .task {
            for step in 1...2 {
                if !reduceMotion { try? await Task.sleep(for: .milliseconds(650)) }
                withAnimation(reduceMotion ? nil : .default) { turnedOn = step }
            }
        }
    }

    private var line: some View {
        Divider().overlay(Palette.divider).padding(.leading, 52).padding(.trailing, 16)
    }

    private func toggle(_ number: Int) -> some View {
        Toggle("", isOn: .constant(turnedOn >= number)).labelsHidden().tint(.green).allowsHitTesting(false)
    }

    private func row(_ number: Int, _ title: String, @ViewBuilder end: () -> some View) -> some View {
        HStack(spacing: 12) {
            Text("\(number)")
                .font(.footnote.weight(.semibold))
                .frame(minWidth: 26, minHeight: 26)
                .background(Palette.cardButton, in: .circle)
            Text(title).font(.body)
            Spacer(minLength: 8)
            end()
        }
        .foregroundStyle(Palette.text)
        .padding(.leading, 14)
        .padding(.trailing, 16)
        .frame(minHeight: 56)
    }
}

extension SetupProgress {
    /// Looks for the keyboard once a second, until the view that waits for it is gone.
    func watch() async {
        while !Task.isCancelled {
            refresh()
            try? await Task.sleep(for: .seconds(1))
        }
    }
}
