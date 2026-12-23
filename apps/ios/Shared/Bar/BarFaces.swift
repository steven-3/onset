import OnsetText
import SwiftUI

/// The names and examples of the modes, from the engine.
enum ModeList {
    static let all = modes()
    static func name(_ id: String) -> String { all.first { $0.id == id }?.name ?? id.capitalized }
}

/// The mode button, and the suggestions while there is text to suggest from.
struct BarRest: View {
    let model: BarModel
    let metrics: BarMetrics
    let suggestions: [Suggestion]
    let onChoose: (Suggestion) -> Void

    var body: some View {
        HStack(spacing: 0) {
            Button { model.handle(.modeTapped) } label: {
                HStack(spacing: 5) {
                    Text(ModeList.name(model.mode))
                        .font(.system(size: metrics.text, weight: .medium)).lineLimit(1)
                        .frame(maxWidth: suggestions.isEmpty ? nil : 110)
                        .fixedSize()
                    Image(systemName: "chevron.up.chevron.down")
                        .font(.system(size: 11, weight: .semibold)).foregroundStyle(.secondary)
                }
                .padding(.leading, metrics.lead)
                .padding(.trailing, 9)
                .frame(maxHeight: .infinity)
                .touchArea(0, metrics.top)
            }
            .buttonStyle(PressStyle())
            .largeContent(ModeList.name(model.mode), symbol: "slider.horizontal.3")
            .modeSpeech(model.mode)
            if suggestions.isEmpty {
                Spacer(minLength: 0)
            } else {
                Rectangle().fill(.separator).frame(width: 1, height: 20)
                SuggestionRow(suggestions: suggestions, size: metrics.text, onChoose: onChoose)
                    .padding(.trailing, metrics.microphoneWidth + metrics.inset + 4)
            }
        }
    }
}

extension View {
    func modeSpeech(_ mode: String) -> some View {
        accessibilityLabel(BarCopy.Spoken.mode).accessibilityValue(ModeList.name(mode))
            .accessibilityHint(BarCopy.Spoken.modeHint)
            .accessibilityInputLabels([ModeList.name(mode), BarCopy.Spoken.mode])
            .accessibilityIdentifier("mode").accessibilitySortPriority(3)
    }
}

/// Three words, or two when three would be cramped.
struct SuggestionRow: View {
    let suggestions: [Suggestion]
    let size: CGFloat
    let onChoose: (Suggestion) -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            row(3)
            row(2)
        }
        .accessibilitySortPriority(2)
    }

    private func row(_ count: Int) -> some View {
        HStack(spacing: 0) {
            ForEach(Array(suggestions.prefix(count).enumerated()), id: \.element.id) { index, suggestion in
                Button { onChoose(suggestion) } label: {
                    Text(suggestion.isVerbatim ? "“\(suggestion.text)”" : suggestion.text)
                        .font(.system(size: size)).lineLimit(1).minimumScaleFactor(0.8)
                        .padding(.horizontal, 5)
                        .frame(minWidth: 68, idealWidth: 68, maxWidth: .infinity, maxHeight: .infinity)
                        .contentShape(Rectangle())
                }
                .buttonStyle(PressStyle())
                .overlay(alignment: .leading) {
                    if index > 0 { Rectangle().fill(.separator).frame(width: 1, height: 20) }
                }
            }
        }
    }
}

struct CancelButton: View {
    let model: BarModel
    let size: CGFloat

    var body: some View {
        Button { model.handle(.cancelTapped) } label: {
            RecordingButtonLabel(kind: .cancel, size: size).touchArea(8, 8)
        }
        .buttonStyle(PressStyle())
        .largeContent(BarCopy.cancel, symbol: "xmark")
        .accessibilityLabel(BarCopy.cancel).accessibilityHint(BarCopy.Spoken.cancelHint)
        .accessibilityIdentifier("cancel").accessibilitySortPriority(1)
    }
}

/// The mode while listening. It can still be changed, and counts for the whole dictation.
struct LiveModeButton: View {
    let model: BarModel
    let size: CGFloat

    var body: some View {
        Button { model.handle(.modeTapped) } label: {
            Text(ModeList.name(model.mode)).font(.system(size: size, weight: .medium)).lineLimit(1).fixedSize()
                .foregroundStyle(Palette.barMuted).touchArea(8, 14)
        }
        .buttonStyle(PressStyle())
        .modeSpeech(model.mode)
    }
}

/// Listening, and the same bar while the words are rewritten: the waveform settles in its place.
struct BarLive: View {
    let model: BarModel
    let metrics: BarMetrics

    private var isFinishing: Bool { model.state.isFinishing }
    private var isRewriting: Bool { model.state == .finishing(isSlow: true) }

    var body: some View {
        HStack(spacing: 0) {
            if !isFinishing {
                CancelButton(model: model, size: metrics.control)
                    .padding(.leading, metrics.inset).padding(.trailing, 12)
                    .transition(.opacity)
            }
            ZStack(alignment: .leading) {
                Color.clear.contentShape(Rectangle()).onTapGesture { model.handle(.toggled) }
                    .accessibilityHidden(true)
                if case .opening(_, isSlow: true) = model.state {
                    Text(BarCopy.starting).font(.system(size: metrics.quietText, weight: .medium))
                        .foregroundStyle(Palette.barText).transition(.opacity)
                } else if let session = model.take?.session {
                    RecordingWave(
                        session: session,
                        microphone: isFinishing ? .closed : model.state.isListening ? .open : .opening)
                        .frame(height: metrics.waveHeight)
                        .allowsHitTesting(false).transition(.opacity)
                }
            }
            .frame(maxWidth: isRewriting ? Tokens.Size.settledWave : .infinity)
            .padding(.leading, isFinishing ? metrics.lead : 0)
            if isRewriting {
                Text(BarCopy.rewriting).font(.system(size: metrics.quietText, weight: .medium)).lineLimit(1).fixedSize()
                    .foregroundStyle(Palette.barText)
                    .padding(.leading, 12)
                    .layoutPriority(1)
                    .transition(.opacity)
                Spacer(minLength: 8)
                keepAsSpoken
                    .padding(.trailing, metrics.inset)
                    .layoutPriority(1)
                    .transition(.opacity)
            } else {
                LiveModeButton(model: model, size: metrics.quietText)
                    .padding(.leading, 12)
                    .padding(.trailing, metrics.control + metrics.inset + 16)
                    .disabled(isFinishing)
                    .opacity(isFinishing ? 0 : 1)
                    .accessibilityHidden(isFinishing)
            }
        }
    }

    private var keepAsSpoken: some View {
        Button { model.handle(.keepAsSpokenTapped) } label: {
            Text(BarCopy.keepAsSpoken).font(.system(size: metrics.quietText, weight: .medium))
                .lineLimit(1).fixedSize()
                .foregroundStyle(Palette.barText)
                .padding(.horizontal, 14).frame(height: metrics.control)
                .background(Palette.barControl, in: .capsule)
                .touchArea(6, metrics.top)
        }
        .buttonStyle(PressStyle())
        .largeContent(BarCopy.keepAsSpoken, symbol: "quote.opening")
        .accessibilityHint(BarCopy.Spoken.keepHint)
    }
}

struct BarHeld: View {
    let model: BarModel
    let metrics: BarMetrics

    var body: some View {
        HStack(spacing: 12) {
            SlideLabel(model: model, size: metrics.text).padding(.leading, 18)
            Spacer(minLength: 0)
            if model.state.isListening, let session = model.take?.session {
                RecordingWave(session: session, microphone: .open)
                    .frame(maxWidth: 110).frame(height: metrics.waveHeight)
            }
        }
        .foregroundStyle(Palette.barText)
        .padding(.trailing, metrics.control + metrics.inset + 24)
    }
}

/// Follows the finger. The only view that reads how far it went.
struct SlideLabel: View {
    let model: BarModel
    let size: CGFloat
    @Environment(\.layoutDirection) private var direction

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "chevron.backward").font(.system(size: size - 2, weight: .semibold))
            Text(BarCopy.slideToCancel).font(.system(size: size, weight: .medium)).lineLimit(1).fixedSize()
        }
        .opacity(1 - Double(model.slide / 72))
        .offset(x: direction == .rightToLeft ? model.slide : -model.slide)
    }
}

struct BarTall: View {
    let model: BarModel
    let metrics: BarMetrics

    var body: some View {
        HStack(spacing: 12) {
            CancelButton(model: model, size: metrics.tallControl).padding(.leading, metrics.tallInset)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 8) {
                    if model.state.isListening, let session = model.take?.session {
                        RecordingWave(session: session, microphone: .open, isMeter: true).frame(height: 13).fixedSize()
                    }
                    if model.state.talk?.isHeld == true {
                        SlideLabel(model: model, size: metrics.smallText)
                    } else {
                        LiveModeButton(model: model, size: metrics.smallText)
                    }
                }
                .frame(height: metrics.isLandscape ? 14 : 15)
                if case .opening(_, isSlow: true) = model.state {
                    Text(BarCopy.starting).font(.system(size: metrics.liveText, weight: .medium))
                        .frame(height: metrics.liveLine * 2, alignment: .top)
                } else if let session = model.take?.session {
                    LiveWords(session: session, metrics: metrics)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.trailing, metrics.tallControl + metrics.tallInset + 12)
        }
        .foregroundStyle(Palette.barText)
    }
}

/// The last two lines of what was heard.
struct LiveWords: View {
    let session: any Dictating
    let metrics: BarMetrics

    var body: some View {
        let words = session.words.text
        Text(Self.end(of: words)).font(.system(size: metrics.liveText, weight: .medium))
            .frame(maxWidth: .infinity, minHeight: metrics.liveLine * 2, alignment: .topLeading)
            .fixedSize(horizontal: false, vertical: true)
            .frame(height: metrics.liveLine * 2, alignment: .bottom).clipped()
            .accessibilityElement().accessibilityLabel(BarCopy.Spoken.liveWords).accessibilityValue(words)
            .accessibilityAddTraits(.updatesFrequently)
    }

    /// Enough for two lines. Cut every 200 characters only, so that the lines do not reflow with
    /// each word.
    static func end(of words: String) -> String {
        let extra = (words.count - 200) / 200 * 200
        guard extra > 0 else { return words }
        let rest = words.dropFirst(extra)
        return String(rest[(rest.firstIndex(of: " ").map(rest.index(after:)) ?? rest.startIndex)...])
    }
}

/// “Text inserted”, “Interrupted” or “Cancelled”. On a narrow phone the sign alone.
struct BarMessage: View {
    let state: BarState
    let metrics: BarMetrics
    let dictateWidth: CGFloat

    private var sign: (symbol: String, color: Color, text: String) {
        switch state {
        case .inserted(wasInterrupted: true): ("phone.down", Palette.barMuted, BarCopy.interrupted)
        case .cancelled: ("xmark", Palette.barMuted, BarCopy.cancelled)
        default: ("checkmark", Palette.barSuccess, BarCopy.inserted)
        }
    }
    private var symbol: some View {
        Image(systemName: sign.symbol).font(.system(size: metrics.quietText, weight: .semibold))
            .foregroundStyle(sign.color)
    }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                symbol
                Text(sign.text).font(.system(size: metrics.quietText, weight: .medium)).lineLimit(1).fixedSize()
                    .foregroundStyle(Palette.barText)
            }
            symbol
        }
        .padding(.leading, metrics.lead)
        .padding(.trailing, dictateWidth + metrics.inset + 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore).accessibilityLabel(sign.text)
        .accessibilitySortPriority(3)
    }
}
