import SwiftUI

/// How long the dictation has been going, on the recording bar. Stop says it to VoiceOver.
struct RecordingTime: View {
    let session: any Dictating

    var body: some View {
        Text(Dictation.clock(session.seconds))
            .font(.button.monospacedDigit())
            .foregroundStyle(Palette.barText)
            .fixedSize()
            // The bar keeps its height.
            .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            .accessibilityHidden(true)
    }
}
