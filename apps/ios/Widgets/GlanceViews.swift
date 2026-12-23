import AppIntents
import SwiftUI
import WidgetKit

// The pieces of the Live Activity. The Island is black whatever the phone’s appearance, and so is
// the card on the Lock Screen, so the colours are the dark ones.

extension Tokens.ColorPair {
    var darkColor: Color {
        Color(
            red: Double((dark >> 16) & 0xFF) / 255, green: Double((dark >> 8) & 0xFF) / 255,
            blue: Double(dark & 0xFF) / 255, opacity: darkAlpha)
    }
}

/// Onset’s mark, or what became of the dictation.
struct GlanceMark: View {
    let glance: Glance
    let size: CGFloat

    var body: some View {
        Group {
            switch glance.stage {
            case .copied:
                Image(systemName: "checkmark").font(.system(size: size - 1, weight: .bold))
            case .copyFailed:
                Image(systemName: "doc.on.doc").font(.system(size: size - 2, weight: .semibold))
            default:
                MarkShape(opening: 0, height: size).frame(width: size * 31 / 32, height: size)
            }
        }
        .foregroundStyle(.white)
        .accessibilityLabel("Onset")
    }
}

struct GlanceTitle: View {
    let glance: Glance
    let isStale: Bool

    var body: some View {
        HStack(spacing: 8) {
            GlanceMark(glance: glance, size: 17)
            Text(title).font(.subheadline.weight(.semibold)).lineLimit(1).foregroundStyle(.white)
        }
        .frame(minHeight: 24)
    }

    private var title: String {
        if isStale { return OutsideWords.stopped }
        return switch glance.stage {
        case .starting: OutsideWords.starting
        case .listening: OutsideWords.listening
        case .finishing: OutsideWords.rewriting
        case .copied: OutsideWords.copiedToClipboard
        case .copyFailed: OutsideWords.tapToCopy
        case .nothingHeard: OutsideWords.nothingHeard
        case .failed: OutsideWords.couldNotListen
        }
    }
}

/// The time since the microphone opened. Counts by itself, without updates.
struct GlanceClock: View {
    let glance: Glance
    let isStale: Bool

    var body: some View {
        if glance.stage == .listening, !isStale {
            Text(timerInterval: glance.since...glance.since.addingTimeInterval(3600), countsDown: false)
                .font(.subheadline.weight(.medium))
                .monospacedDigit()
                .multilineTextAlignment(.trailing)
                .foregroundStyle(.white.opacity(0.62))
                .frame(maxWidth: 52, minHeight: 24, alignment: .trailing)
        }
    }
}

/// The right end of the closed Island.
struct GlanceStatus: View {
    let glance: Glance
    let isStale: Bool

    var body: some View {
        if isStale {
            Image(systemName: "exclamationmark").foregroundStyle(.white)
        } else {
            switch glance.stage {
            case .starting, .finishing:
                ProgressView().progressViewStyle(.circular).tint(.white).frame(width: 18, height: 18)
            case .listening:
                Text(timerInterval: glance.since...glance.since.addingTimeInterval(3600), countsDown: false)
                    .font(.system(size: 15, weight: .semibold))
                    .monospacedDigit()
                    .multilineTextAlignment(.trailing)
                    .foregroundStyle(.white)
                    // Alone it would take all the room there is.
                    .frame(maxWidth: 40, alignment: .trailing)
            case .copied:
                Text(OutsideWords.copied).font(.system(size: 13, weight: .semibold)).foregroundStyle(.white)
            case .copyFailed:
                Text(OutsideWords.copy).font(.system(size: 13, weight: .semibold)).foregroundStyle(.white)
            case .nothingHeard, .failed:
                Image(systemName: "mic.slash").font(.system(size: 14, weight: .semibold)).foregroundStyle(.white)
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
                VStack(spacing: 10) {
                    GlanceWords(words: glance.words)
                    GlanceButtons()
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
        Text(text).font(.subheadline).foregroundStyle(.white.opacity(0.62))
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 8).padding(.vertical, 6)
    }
}

/// The last two lines. A longer text hangs from its end, so new words push old ones out at the top
/// and the newest are always there.
struct GlanceWords: View {
    let words: String
    @ScaledMetric(relativeTo: .body) private var line = 22

    var body: some View {
        ViewThatFits(in: .vertical) {
            text
            text.frame(height: line * 2, alignment: .bottom).clipped()
        }
        .frame(height: line * 2, alignment: .top)
        .padding(.horizontal, 8)
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }

    private var text: some View {
        Text(words)
            .font(.body.weight(.medium))
            .lineHeight(.exact(points: line))
            .foregroundStyle(.white)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct GlanceButtons: View {
    var body: some View {
        HStack(spacing: 8) {
            Button(intent: CancelDictationIntent()) {
                Text(OutsideWords.cancel)
                    .frame(width: 112, height: 44)
                    .background(.white.opacity(0.18), in: .capsule)
                    .foregroundStyle(.white)
            }
            Button(intent: StopDictationIntent()) {
                HStack(spacing: 8) {
                    RoundedRectangle(cornerRadius: 3.5).frame(width: 13, height: 13)
                    Text(OutsideWords.stop)
                }
                .frame(maxWidth: .infinity).frame(height: 44)
                .background(Tokens.Colors.accent.darkColor, in: .capsule)
                .foregroundStyle(Tokens.Colors.onAccent.darkColor)
            }
            .accessibilityLabel(OutsideWords.stopAndCopy)
        }
        .font(.body.weight(.semibold))
        .buttonStyle(.plain)
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }
}

/// The card on the Lock Screen. iOS cuts it at 160 points.
struct LockScreenGlance: View {
    let glance: Glance
    let isStale: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                GlanceTitle(glance: glance, isStale: isStale)
                Spacer(minLength: 8)
                GlanceClock(glance: glance, isStale: isStale)
            }
            .padding(.horizontal, 8)
            GlanceDetail(glance: glance, isStale: isStale)
        }
        .padding(.horizontal, 14).padding(.top, 12).padding(.bottom, 14)
        .activityBackgroundTint(.black.opacity(0.55))
        .activitySystemActionForegroundColor(.white)
    }
}
