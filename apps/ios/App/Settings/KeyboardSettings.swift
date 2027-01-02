import SwiftUI

struct KeyboardSettings: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var settings = model.settings
        CardList {
            Section {
                Button { model.openSetup(at: .keyboard) } label: {
                    LabeledContent(settings.isKeyboardOn ? "Onset keyboard" : "Turn on the keyboard") {
                        HStack(spacing: Tokens.Space.small) {
                            Text(settings.isKeyboardOn ? "On" : "Off").foregroundStyle(Palette.muted)
                            Image(systemName: "chevron.right").font(.help.weight(.semibold)).foregroundStyle(.tertiary)
                                .accessibilityHidden(true)
                        }
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                Picker(SettingWords.label("keyboard_opens_as"), selection: $settings.openingSize) {
                    Text("Last used").tag(AppSettings.OpeningSize.last)
                    Text("Compact").tag(AppSettings.OpeningSize.compact)
                    Text("Full").tag(AppSettings.OpeningSize.full)
                }
                .tint(Palette.muted)
            } footer: {
                Footnote(SettingWords.help("keyboard_opens_as"))
            }
            Section {
                SettingSwitch("live_words_in_field", isOn: $settings.liveWordsInField)
                SettingSwitch("learn_from_edits", isOn: $settings.learnFromEdits).disabled(!settings.saveHistory)
                SettingSwitch("auto_correction", isOn: $settings.autoCorrection)
                SettingSwitch("auto_capitalization", isOn: $settings.autoCapitalization)
                SettingSwitch("key_clicks", isOn: $settings.keyClicks)
                SettingSwitch("haptics", isOn: $settings.haptics)
                SettingSwitch("swipe_to_type", isOn: $settings.swipeToType)
            }
        }
        .navigationTitle("Keyboard")
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct MicrophoneSettings: View {
    @Environment(AppModel.self) private var model

    static func summary(_ minutes: Int) -> String {
        minutes == 0 ? "Off" : "Ready \(time(minutes, .abbreviated))"
    }

    private static func time(_ minutes: Int, _ width: Duration.UnitsFormatStyle.UnitWidth) -> String {
        minutes == 0 ? "Off" : Duration.seconds(minutes * 60).formatted(.units(allowed: [.hours, .minutes], width: width))
    }

    var body: some View {
        @Bindable var settings = model.settings
        CardList {
            Section {
                Picker(SettingWords.label("stay_ready_minutes"), selection: $settings.readyMinutes) {
                    ForEach(AppSettings.readyChoices, id: \.self) { Text(Self.time($0, .wide)).tag($0) }
                }
                .pickerStyle(.inline)
                .labelsHidden()
            } header: {
                CardTitle(SettingWords.label("stay_ready_minutes"))
            } footer: {
                Footnote(SettingWords.help("stay_ready_minutes"))
            }
        }
        .navigationTitle("Microphone")
        .navigationBarTitleDisplayMode(.inline)
    }
}
