import SwiftUI

struct KeyboardSettings: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var settings = model.settings
        CardList {
            Section {
                Button { model.openSetup(at: .keyboard) } label: {
                    LabeledContent {
                        HStack(spacing: 8) {
                            Text(settings.keyboardSeen == nil ? "Off" : "On")
                            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).opacity(0.6)
                        }.foregroundStyle(Palette.muted)
                    } label: {
                        Text(settings.keyboardSeen == nil ? "Turn on the keyboard" : "Keyboard").foregroundStyle(Palette.text)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
            Section {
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
                Toggle(SettingWords.label("live_words_in_field"), isOn: $settings.liveWordsInField)
            } footer: {
                Footnote(SettingWords.help("live_words_in_field"))
            }
            switchWithHelp("auto_capitalization", $settings.autoCapitalization)
            switchWithHelp("key_clicks", $settings.keyClicks)
            switchWithHelp("haptics", $settings.haptics)
            switchWithHelp("swipe_to_type", $settings.swipeToType)
        }
        .navigationTitle("Keyboard")
    }

    private func switchWithHelp(_ id: String, _ isOn: Binding<Bool>) -> some View {
        Section {
            Toggle(SettingWords.label(id), isOn: isOn)
        } footer: {
            Footnote(SettingWords.help(id))
        }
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
    }
}
