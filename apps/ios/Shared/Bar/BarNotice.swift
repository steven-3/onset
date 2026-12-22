import SwiftUI

/// The bar explaining itself: a sign, one or two lines, one button.
struct BarNotice: View {
    let model: BarModel
    let metrics: BarMetrics
    @AccessibilityFocusState private var isFocused: Bool

    var body: some View {
        if case .notice(let notice, let didNotOpen) = model.state {
            let text = BarCopy.text(for: notice, didNotOpen: didNotOpen)
            HStack(spacing: 11) {
                HStack(spacing: 11) {
                    Image(systemName: text.symbol).font(.system(size: 19)).foregroundStyle(.secondary).frame(width: 24)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(metrics.isLandscape && didNotOpen ? text.line : text.title).font(.system(size: metrics.noticeText, weight: .semibold))
                        if !metrics.isLandscape {
                            Text(text.line).font(.system(size: metrics.noticeLine)).foregroundStyle(.secondary)
                        }
                    }
                    .lineLimit(1).minimumScaleFactor(0.75).layoutPriority(1)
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
            .padding(.leading, 14).padding(.trailing, metrics.inset)
            .frame(maxHeight: .infinity)
            .background(alignment: .leading) { progress(of: notice) }
            .onAppear { isFocused = true }
        } else {
            HStack(spacing: 10) {
                Button { model.handle(.stepsClosed) } label: {
                    Image(systemName: "xmark").font(.system(size: metrics.cross, weight: .semibold))
                        .frame(width: metrics.control, height: metrics.control)
                        .background(Palette.barControl, in: .circle).touchArea(8, 8)
                }
                .buttonStyle(PressStyle()).accessibilityLabel(BarCopy.cancel)
                Text(BarCopy.fullAccessTitle).font(.system(size: metrics.noticeText, weight: .semibold))
                    .lineLimit(1).minimumScaleFactor(0.75).layoutPriority(1)
                Spacer(minLength: 0)
                NoticeButton(title: BarCopy.openSettings, metrics: metrics) { model.handle(.noticeTapped) }
            }
            .padding(.horizontal, metrics.inset)
        }
    }

    @ViewBuilder private func progress(of notice: Notice) -> some View {
        if case .languageDownloading(let percent?) = notice {
            GeometryReader { room in
                Rectangle().fill(Palette.barControl).frame(width: room.size.width * CGFloat(percent) / 100)
                    .animation(.easeOut(duration: 0.3), value: percent)
            }
            .accessibilityHidden(true)
        }
    }
}

struct NoticeButton: View {
    let title: String
    let metrics: BarMetrics
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title).font(.system(size: metrics.noticeText, weight: .semibold)).lineLimit(1).fixedSize()
                .foregroundStyle(Palette.onAccent)
                .padding(.horizontal, 16).frame(height: metrics.control)
                .background(Palette.accent, in: .capsule)
                .touchArea(6, metrics.top)
        }
        .buttonStyle(PressStyle())
        .largeContent(title, symbol: "arrow.up.forward")
        .accessibilitySortPriority(3)
    }
}
