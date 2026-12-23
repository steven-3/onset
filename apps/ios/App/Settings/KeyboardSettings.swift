import SwiftUI

struct KeyboardSettings: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var settings = model.settings
        CardList {
            Section {
                Button { model.openSetup(at: .keyboard) } label: {
                    LabeledContent(settings.keyboardSeen == nil ? "Turn on the keyboard" : "Onset keyboard") {
                        HStack(spacing: Tokens.Space.small) {
                            Text(settings.keyboardSeen == nil ? "Off" : "On").foregroundStyle(Palette.muted)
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
                SettingSwitch("auto_capitalization", isOn: $settings.autoCapitalization)
                SettingSwitch("key_clicks", isOn: $settings.keyClicks)
                SettingSwitch("haptics", isOn: $settings.haptics)
                SettingSwitch("swipe_to_type", isOn: $settings.swipeToType)
            }
            if settings.haptics { KeyFeelChoice(feel: $settings.keyFeel) }
        }
        .navigationTitle("Keyboard")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// The feels to compare. Goes once the user has chosen one: see `KeyFeel`.
private struct KeyFeelChoice: View {
    @Binding var feel: KeyFeel

    var body: some View {
        Section {
            Picker(SettingWords.label("key_feel"), selection: $feel) {
                TwoLines(name: "Light", line: "One soft tap for every key.").tag(KeyFeel.light)
                TwoLines(name: "Crisp", line: "Shorter and harder.").tag(KeyFeel.crisp)
                TwoLines(name: "Detailed", line: "Letters, space and delete each feel a little different.").tag(KeyFeel.detailed)
            }
            .pickerStyle(.inline)
            .labelsHidden()
        } header: {
            CardTitle(SettingWords.label("key_feel"))
        } footer: {
            Footnote(SettingWords.help("key_feel"))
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
        .navigationBarTitleDisplayMode(.inline)
    }
}
