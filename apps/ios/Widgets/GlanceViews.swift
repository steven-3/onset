import AppIntents
import SwiftUI
import WidgetKit

// The pieces of the Live Activity. The Island is black whatever the phone’s appearance, so they take
// the colours of the recording bar, and so does the card on the Lock Screen.

/// Onset’s mark, or what became of the dictation.
struct GlanceMark: View {
    let glance: Glance
    let size: CGFloat

    var body: some View {
        Group {
            switch glance.stage {
            case .copied:
                Image(systemName: "checkmark").font(.system(size: size, weight: .semibold))
                    .foregroundStyle(Palette.barSuccess)
            case .copyFailed:
                Image(systemName: "doc.on.doc").font(.system(size: size, weight: .medium)).imageScale(.small)
            default:
                LogoShape().frame(width: size * LogoShape.aspect, height: size)
            }
        }
        .foregroundStyle(Palette.barText)
        .accessibilityLabel("Onset")
    }
}

struct GlanceTitle: View {
    let glance: Glance
    let said: DictationActivity.Said?
    let isStale: Bool

    var body: some View {
        HStack(spacing: Tokens.Space.small) {
            GlanceMark(glance: glance, size: Tokens.Size.glanceMark)
            Text(title).font(.button).lineLimit(1).minimumScaleFactor(0.8).foregroundStyle(Palette.barText)
        }
        .frame(minHeight: Tokens.Space.section)
    }

    private var title: String {
        if isStale { return OutsideWords.stopped }
        return switch glance.stage {
        case .starting: OutsideWords.starting
        case .listening: said?.listening ?? ""
        case .finishing: said?.rewriting ?? ""
        case .copied: said?.copiedToClipboard ?? ""
        case .copyFailed: OutsideWords.tapToCopy
        case .nothingHeard: OutsideWords.nothingHeard
        case .failed: OutsideWords.couldNotListen
        }
    }
}

/// The red dot and the time since the microphone opened. Counts by itself, without updates.
struct GlanceClock: View {
    let glance: Glance
    let isStale: Bool

    var body: some View {
        if glance.stage == .listening, !isStale {
            HStack(spacing: Tokens.Space.small) {
                Circle().fill(Palette.barRecording)
                    .frame(width: Tokens.Size.recordingDot, height: Tokens.Size.recordingDot)
                    .accessibilityHidden(true)
                GlanceTime(since: glance.since)
            }
            .frame(minHeight: Tokens.Space.section)
        }
    }
}

private struct GlanceTime: View {
    let since: Date

    var body: some View {
        Text(timerInterval: since...since.addingTimeInterval(3600), countsDown: false)
            .font(.button)
            .monospacedDigit()
            .multilineTextAlignment(.trailing)
            .foregroundStyle(Palette.barText)
            // Alone it would take all the room there is.
            .frame(maxWidth: Tokens.Size.glanceClock, alignment: .trailing)
    }
}

/// The right end of the closed Island.
struct GlanceStatus: View {
    let glance: Glance
    let said: DictationActivity.Said?
    let isStale: Bool

    var body: some View {
        if isStale {
            Image(systemName: "exclamationmark").foregroundStyle(Palette.barWarning)
        } else {
            switch glance.stage {
            case .starting, .finishing:
                ProgressView().progressViewStyle(.circular).tint(Palette.barText)
                    .frame(width: Tokens.Size.barText, height: Tokens.Size.barText)
            case .listening:
                GlanceTime(since: glance.since)
            case .copied:
                Text(said?.copied ?? "").font(.button).foregroundStyle(Palette.barText)
            case .copyFailed:
                Text(said?.copy ?? "").font(.button).foregroundStyle(Palette.barText)
            case .nothingHeard, .failed:
                Image(systemName: "mic.slash").font(.button).foregroundStyle(Palette.barWarning)
            }
        }
    }
}

/// Under the title: the words and two buttons while it runs, one line afterwards.
struct GlanceDetail: View {
    let glance: Glance
    let isStale: Bool

    var body: some View {
        if isStale {
            line(OutsideWords.tapForWords)
        } else {
            switch glance.stage {
            case .starting, .listening:
                VStack(spacing: Tokens.Space.small) {
                    GlanceWords(words: glance.words)
                    // The Island’s round corners would cut wider buttons.
                    GlanceButtons().padding(.horizontal, Tokens.Space.small)
                }
            case .finishing: GlanceWords(words: glance.words)
            case .copied: line(OutsideWords.howToPaste)
            case .copyFailed: line(OutsideWords.textReady)
            case .nothingHeard: line(OutsideWords.checkMicrophone)
            case .failed: line(OutsideWords.openToTryAgain)
            }
        }
    }

    private func line(_ text: String) -> some View {
        Text(text).font(.subheadline).foregroundStyle(Palette.barMuted)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Tokens.Space.small).padding(.vertical, Tokens.Space.tight)
    }
}

/// The last two lines. A longer text hangs from its end, so new words push old ones out at the top
/// and the newest are always there.
struct GlanceWords: View {
    let words: String
    @ScaledMetric(relativeTo: .body) private var line = Tokens.Size.glanceLine

    var body: some View {
        ViewThatFits(in: .vertical) {
            text
            text.frame(height: line * 2, alignment: .bottom).clipped()
        }
        .frame(height: line * 2, alignment: .top)
        .padding(.horizontal, Tokens.Space.small)
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }

    private var text: some View {
        Text(words)
            .font(.name)
            .lineHeight(.exact(points: line))
            .foregroundStyle(Palette.barText)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct GlanceButtons: View {
    var body: some View {
        HStack(spacing: Tokens.Space.small) {
            Button(intent: CancelDictationIntent()) {
                Text(OutsideWords.cancel)
                    .frame(width: Tokens.Size.glanceCancel, height: Tokens.Size.touch)
                    .background(Palette.barControl, in: Capsule(style: .circular))
                    .foregroundStyle(Palette.barText)
            }
            Button(intent: StopDictationIntent()) {
                HStack(spacing: Tokens.Space.small) {
                    StopGlyph(size: Tokens.Size.barControlCompact)
                    Text(OutsideWords.stop)
                }
                .frame(maxWidth: .infinity).frame(height: Tokens.Size.touch)
                .background(Palette.barText, in: Capsule(style: .circular))
                .foregroundStyle(Palette.barSurface)
            }
            .accessibilityLabel(OutsideWords.stopAndCopy)
        }
        .font(.name)
        .buttonStyle(.plain)
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }
}

/// The card on the Lock Screen. iOS cuts it at 160 points.
struct LockScreenGlance: View {
    let glance: Glance
    let said: DictationActivity.Said?
    let isStale: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.tight) {
            HStack {
                GlanceTitle(glance: glance, said: said, isStale: isStale)
                Spacer(minLength: Tokens.Space.small)
                GlanceClock(glance: glance, isStale: isStale)
            }
            .padding(.horizontal, Tokens.Space.small)
            GlanceDetail(glance: glance, isStale: isStale)
        }
        .padding(.horizontal, Tokens.Space.gap).padding(.vertical, Tokens.Space.gap)
        .activityBackgroundTint(Palette.barSurface)
        .activitySystemActionForegroundColor(Palette.barText)
    }
}
