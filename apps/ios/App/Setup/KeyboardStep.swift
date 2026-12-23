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
            button: canGoOn ? (setup.isSingle ? "Done" : "Continue") : "Open Settings",
            action: canGoOn ? setup.next : openSettings,
            second: canGoOn
                ? SetupChoice(title: "Open Settings", action: openSettings)
                : SetupChoice(title: "Not now", action: setup.finish)
        ) {
            if !setup.isKeyboardOn {
                Group {
                    SwitchesToTurnOn()
                    VStack(alignment: .leading, spacing: Tokens.Space.gap) {
                        Text("iOS asks for Full Access before a keyboard can use the microphone. Without it, the keys still work.")
                        Text("Onset never sends what you type. iOS shows its warning for every keyboard.")
                    }
                    .font(.help)
                    .foregroundStyle(Palette.muted)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, Tokens.Space.row)
                }
                .transition(.opacity)
            }
        }
        .animation(Moves.change, value: setup.isKeyboardOn)
        .task { await setup.watch() }
    }

    private func openSettings() {
        setup.leaveForSettings()
        openURL(URL(string: UIApplication.openSettingsURLString)!)
    }
}

/// The rows of Onset’s page in Settings, in the order they are tapped.
private struct SwitchesToTurnOn: View {
    var body: some View {
        VStack(spacing: 0) {
            row(1, "Keyboards") {
                Image(systemName: "chevron.right").font(.help.weight(.semibold)).foregroundStyle(.tertiary)
            }
            CardDivider()
            row(2, "Onset") { switchOn }
            CardDivider()
            row(3, "Allow Full Access") { switchOn }
        }
        .setupCard()
        // A picture of Settings. The text around it grows further.
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .accessibilityElement()
        .accessibilityLabel("1, tap Keyboards. 2, turn on Onset. 3, turn on Allow Full Access.")
    }

    private var switchOn: some View {
        Toggle("", isOn: .constant(true)).labelsHidden().toggleStyle(OnsetSwitch()).allowsHitTesting(false)
    }

    private func row(_ number: Int, _ title: String, @ViewBuilder end: () -> some View) -> some View {
        HStack(spacing: Tokens.Space.gap) {
            Text("\(number)").monospacedDigit().foregroundStyle(Palette.muted)
            Text(title).foregroundStyle(Palette.text)
            Spacer(minLength: Tokens.Space.small)
            end()
        }
        .font(.words)
        .padding(.vertical, Tokens.Space.small)
        .padding(.horizontal, Tokens.Space.row)
        .frame(minHeight: Tokens.Size.setupRow)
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
