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
    let hasMark: Bool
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
                .padding(.leading, hasMark ? metrics.markLead + metrics.markHeight + 9 : metrics.markLead + 1)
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
            Image(systemName: "xmark").font(.system(size: size * 0.375, weight: .semibold))
                .foregroundStyle(Palette.onAccent)
                .frame(width: size, height: size)
                .background(Palette.liveControl, in: .circle)
                .touchArea(8, 8)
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
                .foregroundStyle(Palette.liveQuiet).touchArea(8, 14)
        }
        .buttonStyle(PressStyle())
        .modeSpeech(model.mode)
    }
}

struct BarLive: View {
    let model: BarModel
    let metrics: BarMetrics

    var body: some View {
        HStack(spacing: 0) {
            CancelButton(model: model, size: metrics.control)
                .padding(.leading, metrics.inset).padding(.trailing, 12)
                .transition(.scale(scale: 0.6).combined(with: .opacity))
            ZStack(alignment: .leading) {
                Color.clear.contentShape(Rectangle()).onTapGesture { model.handle(.toggled) }
                    .accessibilityHidden(true)
                if model.state.isListening, let session = model.take?.session {
                    SoundView(session: session)
                        .frame(height: metrics.waveHeight)
                        .allowsHitTesting(false).transition(.opacity)
                } else if case .opening(_, isSlow: true) = model.state {
                    Text(BarCopy.starting).font(.system(size: metrics.quietText, weight: .medium))
                        .padding(.leading, 26).transition(.opacity)
                }
            }
            .foregroundStyle(Palette.onAccent)
            LiveModeButton(model: model, size: metrics.quietText)
                .padding(.leading, 12)
                .padding(.trailing, metrics.control + metrics.inset + 16)
        }
    }
}

/// The waveform while the microphone is open. With Reduce Motion the bars stay where they are.
struct SoundView: View {
    let session: any Dictating
    @Environment(\.accessibilityReduceMotion) private var reducesMotion

    var body: some View {
        WaveformView(session: session, style: reducesMotion ? .still(count: 12) : .moving, isRunning: true)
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
                SoundView(session: session).frame(maxWidth: 110).frame(height: metrics.waveHeight)
            }
        }
        .foregroundStyle(Palette.onAccent)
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
                        WaveformView(session: session, style: .still(count: 7), isRunning: true)
                            .frame(width: 33, height: 13).foregroundStyle(Palette.onAccent)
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
        .foregroundStyle(Palette.onAccent)
    }
}

/// The last two lines of what was heard.
struct LiveWords: View {
    let session: any Dictating
    let metrics: BarMetrics

    var body: some View {
        let words = session.words.text
        Text(Self.end(of: words)).font(.system(size: metrics.liveText, weight: .medium))
            .lineSpacing(0).fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, minHeight: metrics.liveLine * 2, alignment: .topLeading)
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

struct BarFinishing: View {
    let model: BarModel
    let metrics: BarMetrics

    var body: some View {
        HStack(spacing: 0) {
            if model.state == .finishing(isSlow: true) {
                Text(BarCopy.rewriting).font(.system(size: metrics.text, weight: .medium)).lineLimit(1)
                    .foregroundStyle(.secondary)
                Spacer(minLength: 8)
                Button { model.handle(.keepAsSpokenTapped) } label: {
                    Text(BarCopy.keepAsSpoken).font(.system(size: metrics.quietText, weight: .medium))
                        .lineLimit(1).fixedSize()
                        .padding(.horizontal, 14).frame(height: metrics.control)
                        .background(Palette.barControl, in: .capsule)
                        .touchArea(6, metrics.top)
                }
                .buttonStyle(PressStyle())
                .largeContent(BarCopy.keepAsSpoken, symbol: "quote.opening")
                .accessibilityHint(BarCopy.Spoken.keepHint)
            }
        }
        .padding(.leading, metrics.markLead + metrics.markHeight + 10).padding(.trailing, metrics.inset)
    }
}

/// “Text inserted”, “Interrupted” or “Cancelled”. On a narrow phone the sign alone.
struct BarMessage: View {
    let state: BarState
    let metrics: BarMetrics
    let dictateWidth: CGFloat

    private var sign: (symbol: String, text: String) {
        switch state {
        case .inserted(wasInterrupted: true): ("phone.down", BarCopy.interrupted)
        case .cancelled: ("xmark", BarCopy.cancelled)
        default: ("checkmark", BarCopy.inserted)
        }
    }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                Image(systemName: sign.symbol).font(.system(size: metrics.quietText, weight: .semibold))
                Text(sign.text).font(.system(size: metrics.quietText, weight: .medium)).lineLimit(1).fixedSize()
            }
            Image(systemName: sign.symbol).font(.system(size: metrics.quietText, weight: .semibold))
        }
        .padding(.leading, metrics.markLead)
        .padding(.trailing, dictateWidth + metrics.inset + 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore).accessibilityLabel(sign.text)
        .accessibilitySortPriority(3)
    }
}
