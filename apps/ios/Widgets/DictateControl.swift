import AppIntents
import SwiftUI
import WidgetKit

/// Dictate in Control Center, on the Lock Screen and on the Action Button.
struct DictateControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: DictateControlKind.id, provider: IsListening()) { isListening in
            ControlWidgetButton(action: DictateIntent()) {
                Label(
                    isListening ? OutsideWords.stop : OutsideWords.dictate,
                    systemImage: isListening ? "stop.fill" : "mic.fill")
                    .controlWidgetActionHint(isListening ? OutsideWords.stopAndCopy : OutsideWords.dictate)
            }
            .tint(Palette.barText)
        }
        .displayName("Dictate")
        .description("Talk, then press again. The clean text is on the clipboard.")
    }

    private struct IsListening: ControlValueProvider {
        let previewValue = false
        func currentValue() async throws -> Bool { LinkFolder.shared.appIsListening }
    }
}
