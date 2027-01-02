import SwiftUI

struct SpeechSettings: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var settings = model.settings
        CardList {
            Section {
                LanguagePicker()
                LanguageDownload()
            } footer: {
                Footnote("Apple’s speech recognition for each language downloads once. After that your speech becomes text on this iPhone, without the internet.")
            }
            Section { SettingSwitch("own_voice", isOn: $settings.ownVoice) }
            AppleRewriting()
        }
        .navigationTitle("Speech")
        .navigationBarTitleDisplayMode(.inline)
        .task { await model.speech.check() }
    }
}

struct LanguagePicker: View {
    /// The language under its label, for a long name or large text.
    var isStacked = false
    @Environment(AppModel.self) private var model
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let label = SettingWords.label("language")
        if isStacked || typeSize.isAccessibilitySize {
            // The system’s own button cuts a long name.
            let name = SpeechLanguage.name(model.speech.chosen)
            Menu { picker.pickerStyle(.inline) } label: {
                VStack(alignment: .leading, spacing: Tokens.Space.unit) {
                    Text(label).foregroundStyle(Palette.text)
                    Text("\(name) \(Image(systemName: "chevron.up.chevron.down"))").foregroundStyle(Palette.muted)
                        .lineLimit(typeSize.isAccessibilitySize ? nil : 1).minimumScaleFactor(0.8)
                }
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(label)
            .accessibilityValue(name)
        } else {
            picker
        }
    }

    private var picker: some View {
        let speech = model.speech
        let chosen = Binding { speech.chosen.identifier(.bcp47) } set: { id in
            guard let locale = speech.languages.first(where: { $0.identifier(.bcp47) == id }) else { return }
            Task { await speech.choose(locale) }
        }
        return Picker(SettingWords.label("language"), selection: chosen) {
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
                ReadyLabel("\(name) is ready")
            case .downloading(let done):
                ProgressView(value: done) {
                    Text("Downloading \(name): \(Int(done * 100))%").monospacedDigit()
                }
                .tint(Palette.accent)
            case .missing, .failed:
                LabeledContent {
                    Button(speech.state == .failed ? "Try again" : "Download") { speech.startDownload() }
                        .buttonStyle(.mainInRow)
                } label: {
                    Text(speech.state == .failed ? "The download stopped" : "Not on this iPhone yet")
                }
            case .unsupported:
                Text("Onset can’t understand \(name) yet. Choose another language.").foregroundStyle(Palette.muted)
            }
        }
        .animation(Moves.change, value: speech.state)
    }
}
