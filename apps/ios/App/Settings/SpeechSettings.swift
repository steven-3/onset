import SwiftUI

struct SpeechSettings: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        CardList {
            Section {
                LanguagePicker()
                LanguageDownload()
            } footer: {
                Footnote("Apple’s speech recognition for each language downloads once. After that your speech becomes text on this iPhone, without the internet.")
            }
            AppleRewriting()
        }
        .navigationTitle("Speech")
        .task { await model.speech.check() }
    }
}

struct LanguagePicker: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let speech = model.speech
        let chosen = Binding { speech.chosen.identifier(.bcp47) } set: { id in
            guard let locale = speech.languages.first(where: { $0.identifier(.bcp47) == id }) else { return }
            Task { await speech.choose(locale) }
        }
        Picker(SettingWords.label("language"), selection: chosen) {
            if speech.state == .unsupported || speech.languages.isEmpty {
                Text(SpeechLanguage.name(speech.chosen)).tag(chosen.wrappedValue)
            }
            ForEach(speech.languages, id: \.self) { Text(SpeechLanguage.name($0)).tag($0.identifier(.bcp47)) }
        }
        .tint(Palette.muted)
    }
}

/// Where Apple’s download for the language is, and the button to start it.
struct LanguageDownload: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let speech = model.speech
        let name = SpeechLanguage.name(speech.chosen, withRegion: false)
        Group {
            switch speech.state {
            case .checking:
                Text("Checking \(name)…").foregroundStyle(Palette.muted)
            case .ready:
                Label("\(name) is ready", systemImage: "checkmark")
            case .downloading(let done):
                ProgressView(value: done) {
                    Text("Downloading \(name): \(Int(done * 100))%").monospacedDigit()
                }
                .tint(Palette.text)
            case .missing, .failed:
                LabeledContent {
                    Button { speech.startDownload() } label: {
                        CardButtonLabel(title: speech.state == .failed ? "Try again" : "Download", symbol: "arrow.down")
                    }
                    .buttonStyle(ShrinkStyle())
                } label: {
                    Text(speech.state == .failed ? "The download stopped" : "\(name) is not on this iPhone yet")
                }
            case .unsupported:
                Text("Onset can’t understand \(name) yet. Choose another language.").foregroundStyle(Palette.muted)
            }
        }
        .animation(Moves.text, value: speech.state)
    }
}
