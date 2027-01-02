import SwiftUI

/// The bar explaining itself: a sign, one or two lines, one button.
struct BarNotice: View {
    let model: BarModel
    let metrics: BarMetrics
    @AccessibilityFocusState private var isFocused: Bool

    var body: some View {
        if case .notice(let notice, let didNotOpen) = model.state {
            let text = BarCopy.text(for: notice, didNotOpen: didNotOpen)
            HStack(spacing: Tokens.Space.gap) {
                HStack(spacing: Tokens.Space.gap) {
                    Image(systemName: text.symbol).font(.system(size: metrics.text)).foregroundStyle(Self.color(of: notice))
                        .frame(width: Tokens.Space.section)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(metrics.isLandscape && didNotOpen ? text.line : text.title).font(.system(size: metrics.noticeText, weight: .medium))
                        if !metrics.isLandscape {
                            Text(text.line).font(.system(size: metrics.noticeLine)).foregroundStyle(Palette.barMuted)
                        }
                    }
                    .lineLimit(1).minimumScaleFactor(0.7).layoutPriority(1)
                    Spacer(minLength: 0)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(text.title). \(text.line)")
                .accessibilityFocused($isFocused)
                .accessibilitySortPriority(4)
                if let title = text.button {
                    NoticeButton(title: title, metrics: metrics) { model.handle(.noticeTapped) }
                }
            }
            .padding(.leading, metrics.lead).padding(.trailing, metrics.inset)
            .frame(maxHeight: .infinity)
            .onAppear { isFocused = true }
        } else {
            HStack(spacing: Tokens.Space.gap) {
                Button { model.handle(.stepsClosed) } label: {
                    RecordingButtonLabel(kind: .cancel, size: metrics.control).touchArea(Tokens.Space.small, Tokens.Space.small)
                }
                .buttonStyle(PressStyle()).accessibilityLabel(BarCopy.cancel)
                Text(BarCopy.fullAccessTitle).font(.system(size: metrics.noticeText, weight: .medium))
                    .lineLimit(1).minimumScaleFactor(0.75).layoutPriority(1)
                Spacer(minLength: 0)
                NoticeButton(title: BarCopy.openSettings, metrics: metrics) { model.handle(.noticeTapped) }
            }
            .padding(.horizontal, metrics.inset)
        }
    }

    private static func color(of notice: Notice) -> Color {
        switch notice {
        case .wordsSafe: Palette.barMuted
        case .learned: Palette.barSuccess
        default: Palette.barWarning
        }
    }
}

struct NoticeButton: View {
    let title: String
    let metrics: BarMetrics
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title).font(.system(size: metrics.noticeText, weight: .medium)).lineLimit(1).fixedSize()
                .foregroundStyle(Palette.onAction)
                .padding(.horizontal, Tokens.Space.row).frame(height: metrics.control)
                .background(Palette.action, in: Capsule(style: .circular))
                .touchArea(Tokens.Space.tight, metrics.top)
        }
        .buttonStyle(PressStyle())
        .largeContent(title, symbol: "arrow.up.forward")
        .accessibilitySortPriority(3)
    }
}
