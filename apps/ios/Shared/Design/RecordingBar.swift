import SwiftUI

/// The dark capsule of a dictation, the same in light and dark. What stands on it takes the dark
/// colours. Without `isOn` the content stays as it is.
private struct RecordingBar<S: InsettableShape>: ViewModifier {
    let shape: S
    let isOn: Bool
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        content
            .environment(\.colorScheme, isOn ? .dark : scheme)
            .background { shape.fill(Palette.barSurface).opacity(isOn ? 1 : 0) }
            .overlay {
                shape.strokeBorder(Palette.barEdge, lineWidth: Tokens.Space.hairline)
                    .opacity(isOn ? 1 : 0)
                    .allowsHitTesting(false)
            }
    }
}

extension View {
    func recordingBar(isOn: Bool = true, in shape: some InsettableShape = .capsule) -> some View {
        modifier(RecordingBar(shape: shape, isOn: isOn))
    }
}

/// The red dot and the waveform: what a recording bar shows of the sound.
struct RecordingWave: View {
    enum Microphone { case opening, open, closed }

    let session: any Dictating
    let microphone: Microphone
    /// A few bars beside live words.
    var isMeter = false

    private static let meterBars: CGFloat = 7

    var body: some View {
        HStack(spacing: isMeter ? Tokens.Space.small : Tokens.Space.gap) {
            if microphone != .closed {
                Circle().fill(Palette.barRecording)
                    .frame(width: Tokens.Size.recordingDot, height: Tokens.Size.recordingDot)
                    .opacity(microphone == .open ? 1 : 0)
                    .accessibilityHidden(true)
            }
            WaveformView(session: session, isRunning: microphone == .open)
                .frame(width: isMeter ? Self.meterBars * Tokens.Wave.waveformStep : nil)
        }
    }
}

/// A round button on the recording bar. Stop is the main one.
struct RecordingButtonLabel: View {
    enum Kind { case cancel, stop }

    let kind: Kind
    let size: CGFloat

    var body: some View {
        ZStack {
            switch kind {
            case .cancel:
                Circle().fill(Palette.barControl)
                Image(systemName: "xmark")
                    .font(.system(size: Tokens.Size.barCross * size / Tokens.Size.barControlCompact, weight: .semibold))
                    .foregroundStyle(Palette.barText)
            case .stop:
                Circle().fill(Palette.barText)
                StopGlyph(size: size)
            }
        }
        .frame(width: size, height: size)
    }
}

/// The square in a Stop button of this size.
struct StopGlyph: View {
    let size: CGFloat

    var body: some View {
        let scale = size / Tokens.Size.barControlCompact
        RoundedRectangle(cornerRadius: Tokens.Size.stopGlyphRadius * scale, style: .continuous)
            .fill(Palette.barSurface)
            .frame(width: Tokens.Size.stopGlyph * scale, height: Tokens.Size.stopGlyph * scale)
    }
}
