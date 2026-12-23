import OnsetText
import SwiftUI

/// The modes in the place of the keys, and Insert last after them.
struct ModePanel: View {
    let model: BarModel
    let metrics: BarMetrics

    private enum Cell: Identifiable {
        case mode(ModeInfo), insertLast(String)
        var id: String { if case .mode(let mode) = self { mode.id } else { "insert-last" } }
    }

    var body: some View {
        let cells = ModeList.all.map(Cell.mode) + (model.lastText.map { [.insertLast($0)] } ?? [])
        // Compact in landscape has room for one row.
        let rows = metrics.isLandscape && metrics.size == .compact ? 1 : 2
        let gap = metrics.tileGap
        let above = gap - (metrics.stripHeight(isTall: false) - metrics.top - metrics.barHeight)
        let height = (metrics.keysHeight - above - Tokens.Space.unit - gap * CGFloat(rows - 1)) / CGFloat(rows)

        // Not in a scroll view: iOS blurs the edge of one that lies next to glass.
        LazyVGrid(
            columns: Array(repeating: GridItem(.flexible(), spacing: gap), count: rows == 1 ? 6 : 3), spacing: gap
        ) {
            ForEach(cells) { cell in button(cell).frame(height: height) }
        }
        .padding(.top, above)
    }

    @ViewBuilder private func button(_ cell: Cell) -> some View {
        let showsExample = metrics.size == .full
        switch cell {
        case .mode(let mode):
            ModeCell(
                title: mode.name, example: showsExample ? mode.example : nil,
                symbol: mode.id == model.mode ? "checkmark" : nil, isChosen: mode.id == model.mode
            ) { model.handle(.modeChosen(mode.id)) }
        case .insertLast(let text):
            ModeCell(
                title: BarCopy.insertLast, example: showsExample ? text : nil,
                symbol: showsExample ? nil : "clock", isChosen: false
            ) { model.handle(.insertLastTapped) }
        }
    }
}

private struct ModeCell: View {
    let title: String
    let example: String?
    let symbol: String?
    let isChosen: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: Tokens.Space.unit) {
                HStack(spacing: Tokens.Space.tight) {
                    if example == nil { sign }
                    Text(title).font(.system(size: Tokens.Size.barText, weight: .medium))
                        .lineLimit(1).minimumScaleFactor(0.8)
                    if example != nil {
                        Spacer(minLength: 0)
                        sign
                    }
                }
                if let example {
                    Text(example).font(.system(size: Tokens.Size.barSmallText))
                        .foregroundStyle(isChosen ? Palette.text : Palette.secondary)
                        .lineLimit(4).multilineTextAlignment(.leading)
                }
            }
            .padding(.horizontal, Tokens.Space.small).padding(.vertical, example == nil ? 0 : Tokens.Space.small)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: example == nil ? .center : .topLeading)
            .background(isChosen ? Palette.keyPressed : Palette.key, in: .rect(cornerRadius: Tokens.Size.keyRadius))
            .contentShape(Rectangle())
        }
        .buttonStyle(PressStyle())
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }

    @ViewBuilder private var sign: some View {
        if let symbol { Image(systemName: symbol).font(.system(size: Tokens.Size.barSmallText, weight: .semibold)) }
    }
}

/// How to turn on Full Access, in the place of the keys: iOS may refuse to open Settings from here.
struct FullAccessSteps: View {
    let metrics: BarMetrics

    var body: some View {
        ViewThatFits(in: .vertical) {
            VStack(alignment: .leading, spacing: Tokens.Space.gap) { steps }
            HStack(spacing: Tokens.Space.row) { steps }
        }
        .padding(.leading, Tokens.Space.inset)
        .frame(maxWidth: .infinity, maxHeight: metrics.size == .full ? nil : .infinity, alignment: .leading)
        .padding(.top, metrics.size == .full && !metrics.isLandscape ? Tokens.Space.row : 0)
    }

    private var steps: some View {
        ForEach(Array(BarCopy.fullAccessSteps.enumerated()), id: \.offset) { index, step in
            HStack(spacing: Tokens.Space.gap) {
                Text("\(index + 1)").font(.system(size: Tokens.Size.barSmallText, weight: .medium)).monospacedDigit()
                    .frame(width: Tokens.Space.section, height: Tokens.Space.section).background(Palette.key, in: .circle)
                Text(step).font(.system(size: Tokens.Size.barTextFull)).lineLimit(1).minimumScaleFactor(0.7)
            }
            .accessibilityElement(children: .combine)
        }
    }
}
