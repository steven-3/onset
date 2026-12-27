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
    /// To the small keyboard. Nil where there is no room for the button.
    let onCompact: (() -> Void)?
    let onMode: () -> Void
    let onChoose: (Suggestion) -> Void

    var body: some View {
        HStack(spacing: 0) {
            Button(action: onMode) {
                HStack(spacing: Tokens.Space.unit) {
                    Text(ModeList.name(model.mode))
                        .font(.system(size: metrics.text, weight: .medium)).lineLimit(1)
                        .frame(maxWidth: suggestions.isEmpty ? nil : Tokens.Size.suggestionMode)
                        .fixedSize()
                    Image(systemName: "chevron.up.chevron.down")
                        .font(.system(size: Tokens.Size.barChevron, weight: .semibold)).foregroundStyle(.secondary)
                }
                .padding(.leading, metrics.lead)
                .padding(.trailing, Tokens.Space.small)
                .frame(maxHeight: .infinity)
                .touchArea(0, metrics.top)
            }
            .buttonStyle(PressStyle())
            .largeContent(ModeList.name(model.mode), symbol: "slider.horizontal.3")
            .modeSpeech(model.mode)
            if suggestions.isEmpty {
                Spacer(minLength: 0)
                if let onCompact {
                    CompactButton(metrics: metrics, action: onCompact)
                        .padding(.trailing, metrics.dictateWidth + metrics.inset + Tokens.Space.unit)
                }
            } else {
                BarDivider()
                SuggestionRow(suggestions: suggestions, metrics: metrics, onChoose: onChoose)
                    .padding(.trailing, metrics.microphoneWidth + metrics.inset + Tokens.Space.unit)
            }
        }
    }
}

/// Leaves the letters for the talk bar and a few keys. It stands in the bar because Apple’s last row
/// has no place for it, and goes while suggestions need its room.
private struct CompactButton: View {
    let metrics: BarMetrics
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "rectangle.compress.vertical").font(.system(size: metrics.text))
                .foregroundStyle(.secondary)
                .frame(width: Tokens.Size.touch).frame(maxHeight: .infinity)
                .touchArea(0, metrics.top)
        }
        .buttonStyle(PressStyle())
        .largeContent(BarCopy.Spoken.compact, symbol: "rectangle.compress.vertical")
        .accessibilityLabel(BarCopy.Spoken.compact)
        .accessibilityIdentifier("compact").accessibilitySortPriority(2)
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

private struct BarDivider: View {
    var body: some View {
        Rectangle().fill(.separator).frame(width: Tokens.Space.hairline, height: Tokens.Space.menu)
    }
}

/// Three words, or two when three would be cramped. Written out, without `ForEach`: SwiftUI fills one
/// that is inside `ViewThatFits` on a thread of its own, where our code may not run.
struct SuggestionRow: View {
    let suggestions: [Suggestion]
    let metrics: BarMetrics
    let onChoose: (Suggestion) -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            if suggestions.count > 2 {
                HStack(spacing: 0) {
                    word(0)
                    BarDivider()
                    word(1)
                    BarDivider()
                    word(2)
                }
            }
            HStack(spacing: 0) {
                word(0)
                if suggestions.count > 1 {
                    BarDivider()
                    word(1)
                }
            }
        }
        .accessibilitySortPriority(2)
    }

    private func word(_ index: Int) -> some View {
        SuggestionButton(suggestion: suggestions[index], metrics: metrics, onChoose: onChoose)
    }
}

private struct SuggestionButton: View {
    let suggestion: Suggestion
    let metrics: BarMetrics
    let onChoose: (Suggestion) -> Void

    var body: some View {
        Button { onChoose(suggestion) } label: {
            Text(suggestion.isVerbatim ? "“\(suggestion.text)”" : suggestion.text)
                .font(.system(size: metrics.suggestionText)).lineLimit(1).minimumScaleFactor(0.8)
                .foregroundStyle(suggestion.isNext ? AnyShapeStyle(.primary) : AnyShapeStyle(Palette.suggestion))
                .padding(.horizontal, Tokens.Space.unit)
                .frame(minWidth: Tokens.Size.suggestion, idealWidth: Tokens.Size.suggestion, maxWidth: .infinity, maxHeight: .infinity)
                // What space will put in.
                .background { if suggestion.isNext { Capsule().fill(Palette.suggestionNext).frame(height: metrics.control) } }
                .contentShape(Rectangle())
        }
        .buttonStyle(PressStyle())
    }
}

struct CancelButton: View {
    let model: BarModel
    let size: CGFloat

    var body: some View {
        Button { model.handle(.cancelTapped) } label: {
            RecordingButtonLabel(kind: .cancel, size: size).touchArea(Tokens.Space.small, Tokens.Space.small)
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
                .foregroundStyle(Palette.barMuted).touchArea(Tokens.Space.tight, Tokens.Space.row)
        }
        .buttonStyle(PressStyle())
        .modeSpeech(model.mode)
    }
}

/// How long the microphone has been open. Stop says it to VoiceOver.
struct SpokenTime: View {
    let model: BarModel
    let size: CGFloat

    var body: some View {
        Text(Duration.seconds(model.secondsSpoken), format: .time(pattern: .minuteSecond))
            .font(.system(size: size, weight: .medium)).monospacedDigit().lineLimit(1).fixedSize()
            .foregroundStyle(Palette.barText)
            .accessibilityHidden(true)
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
                    .padding(.leading, metrics.inset).padding(.trailing, Tokens.Space.gap)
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
                    .padding(.leading, Tokens.Space.gap)
                    .layoutPriority(1)
                    .transition(.opacity)
                Spacer(minLength: Tokens.Space.small)
                keepAsSpoken
                    .padding(.trailing, metrics.inset)
                    .layoutPriority(1)
                    .transition(.opacity)
            } else {
                HStack(spacing: Tokens.Space.gap) {
                    SpokenTime(model: model, size: metrics.quietText).opacity(model.state.isListening ? 1 : 0)
                    LiveModeButton(model: model, size: metrics.quietText)
                }
                .padding(.leading, Tokens.Space.gap)
                .padding(.trailing, metrics.control + metrics.inset + Tokens.Space.row)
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
                .padding(.horizontal, Tokens.Space.row).frame(height: metrics.control)
                .background(Palette.barControl, in: Capsule(style: .circular))
                .touchArea(Tokens.Space.tight, metrics.top)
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
        HStack(spacing: Tokens.Space.gap) {
            SlideLabel(model: model, size: metrics.quietText).padding(.leading, metrics.lead)
            Spacer(minLength: 0)
            if model.state.isListening, let session = model.take?.session {
                RecordingWave(session: session, microphone: .open)
                    .frame(maxWidth: Tokens.Size.settledWave).frame(height: metrics.waveHeight)
                SpokenTime(model: model, size: metrics.quietText)
            }
        }
        .foregroundStyle(Palette.barText)
        .padding(.trailing, metrics.control + metrics.inset + Tokens.Space.row)
    }
}

/// Follows the finger. The only view that reads how far it went.
struct SlideLabel: View {
    let model: BarModel
    let size: CGFloat
    @Environment(\.layoutDirection) private var direction

    var body: some View {
        HStack(spacing: Tokens.Space.tight) {
            Image(systemName: "chevron.backward").font(.system(size: size, weight: .medium)).imageScale(.small)
            Text(BarCopy.slideToCancel).font(.system(size: size, weight: .medium)).lineLimit(1).fixedSize()
        }
        .opacity(1 - Double(model.slide / BarModel.Limit.cancelDistance))
        .offset(x: direction == .rightToLeft ? model.slide : -model.slide)
    }
}

struct BarTall: View {
    let model: BarModel
    let metrics: BarMetrics

    var body: some View {
        HStack(spacing: Tokens.Space.gap) {
            CancelButton(model: model, size: metrics.tallControl).padding(.leading, metrics.tallInset)
            VStack(alignment: .leading, spacing: Tokens.Space.optical) {
                HStack(spacing: Tokens.Space.small) {
                    if model.state.isListening, let session = model.take?.session {
                        RecordingWave(session: session, microphone: .open, isMeter: true)
                            .frame(height: metrics.smallText).fixedSize()
                        SpokenTime(model: model, size: metrics.smallText)
                    }
                    if model.state.talk?.isHeld == true {
                        SlideLabel(model: model, size: metrics.smallText)
                    } else {
                        LiveModeButton(model: model, size: metrics.smallText)
                    }
                }
                .frame(height: metrics.smallLine)
                if case .opening(_, isSlow: true) = model.state {
                    Text(BarCopy.starting).font(.system(size: metrics.liveText, weight: .medium))
                        .frame(height: metrics.liveLine * 2, alignment: .top)
                } else if let session = model.take?.session {
                    LiveWords(session: session, metrics: metrics)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.trailing, metrics.tallControl + metrics.tallInset + Tokens.Space.gap)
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
            HStack(spacing: Tokens.Space.small) {
                symbol
                Text(sign.text).font(.system(size: metrics.quietText, weight: .medium)).lineLimit(1).fixedSize()
                    .foregroundStyle(Palette.barText)
            }
            symbol
        }
        .padding(.leading, metrics.lead)
        .padding(.trailing, dictateWidth + metrics.inset + Tokens.Space.tight)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore).accessibilityLabel(sign.text)
        .accessibilitySortPriority(3)
    }
}
