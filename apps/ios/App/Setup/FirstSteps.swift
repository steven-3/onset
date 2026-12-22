import SwiftUI

struct WelcomeStep: View {
    let setup: SetupProgress

    var body: some View {
        SetupPage(
            title: "Talk. Onset writes it.", message: "Your speech becomes text on this iPhone.",
            button: "Continue", action: setup.next
        ) {
            VStack(spacing: 13) {
                SetupReason(symbol: "keyboard", title: "In every app", text: "A keyboard with a talk bar. Your words appear as you speak.")
                SetupReason(symbol: "slider.horizontal.3", title: "Written the way you want", text: "Casual, professional or a prompt. No “um”, no false starts.")
                SetupReason(symbol: "lock", title: "Yours", text: "No account, and no recording leaves this iPhone.")
            }
            .padding(.top, 14)
        }
    }
}

struct MicrophoneStep: View {
    let setup: SetupProgress
    @Environment(\.openURL) private var openURL

    var body: some View {
        switch setup.microphone {
        case .notAsked:
            // App Review wants the system’s question to follow: no “Allow” of our own, no way around it.
            SetupPage(
                title: "Onset needs to hear you",
                message: "iOS asks you next. Onset listens only while you dictate.",
                button: "Continue", action: { Task { await setup.askForMicrophone() } })
        case .allowed:
            SetupPage(
                title: "Onset can hear you", message: "It listens only while you dictate.",
                button: "Continue", action: setup.next)
        case .refused:
            SetupPage(
                title: "Microphone is off", message: "Turn it on for Onset in Settings.",
                button: "Open Settings", action: { openURL(URL(string: UIApplication.openSettingsURLString)!) },
                second: SetupChoice(title: "Not now", action: setup.next))
        }
    }
}

struct SpeechStep: View {
    let setup: SetupProgress
    @Environment(AppModel.self) private var model

    var body: some View {
        let speech = model.speech
        let name = SpeechLanguage.name(speech.chosen, withRegion: false)
        let canDownload = speech.state == .missing || speech.state == .failed
        SetupPage(
            title: "Get \(name) ready",
            message: "Apple’s speech recognition downloads once. After that it works without the internet.",
            button: canDownload ? "Download" : "Continue",
            action: canDownload ? speech.startDownload : setup.next,
            second: canDownload ? SetupChoice(title: "Not now", action: setup.next) : nil
        ) {
            VStack(spacing: 0) {
                LanguageRow()
                Divider().overlay(Palette.divider).padding(.leading, 16)
                Status(state: speech.state, name: name)
                    .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 6)
            }
            .font(.body)
            .foregroundStyle(Palette.text)
            .background(Palette.panel, in: .rect(cornerRadius: Tokens.Size.cardRadius))
            if case .downloading = speech.state {
                Text("You can go on. The download continues.").font(.footnote).foregroundStyle(Palette.muted)
                    .transition(.opacity)
            }
        }
        .animation(Moves.text, value: speech.state)
        .task { await speech.check() }
    }

    private struct LanguageRow: View {
        var body: some View {
            HStack {
                Text("Language")
                Spacer()
                LanguagePicker().labelsHidden()
            }
            .frame(minHeight: 52)
            .padding(.leading, 16)
            .padding(.trailing, 6)
        }
    }

    private struct Status: View {
        let state: SpeechLanguage.State
        let name: String

        var body: some View {
            switch state {
            case .checking: Text("Checking…").foregroundStyle(Palette.muted)
            case .ready: Label("\(name) is ready", systemImage: "checkmark").labelStyle(TightLabel(spacing: 8))
            case .missing: Text("Not on this iPhone yet").foregroundStyle(Palette.muted)
            case .failed: Text("The download stopped. Check your connection, then try again.").foregroundStyle(Palette.muted)
            case .unsupported: Text("Onset can’t understand \(name) yet. Choose another language.").foregroundStyle(Palette.muted)
            case .downloading(let done):
                ProgressView(value: done) { Text("Downloading: \(Int(done * 100))%").monospacedDigit() }
                    .tint(Palette.text)
            }
        }
    }
}
