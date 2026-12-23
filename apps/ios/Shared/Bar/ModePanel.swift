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
        let isOneRow = metrics.isLandscape && metrics.size == .compact
        let across = isOneRow ? cells.count : 3
        let gap = metrics.tileGap

        VStack(spacing: gap) {
            ForEach(0..<(isOneRow ? 1 : 2), id: \.self) { row in
                HStack(spacing: gap) {
                    ForEach(cells.dropFirst(row * across).prefix(across)) { button($0) }
                    // The next cells keep their width when the row is not full.
                    ForEach(0..<max(0, min(across, across * (row + 1) - cells.count)), id: \.self) { _ in Color.clear }
                }
            }
        }
        .padding(.top, gap - (metrics.stripHeight(isTall: false) - metrics.top - metrics.barHeight))
        .padding(.bottom, Tokens.Space.unit)
    }

    @ViewBuilder private func button(_ cell: Cell) -> some View {
        let showsExample = metrics.size == .full
        switch cell {
        case .mode(let mode):
            ModeCell(
                title: mode.name, isLow: metrics.isLandscape, example: showsExample ? mode.example : nil,
                symbol: mode.id == model.mode ? "checkmark" : nil, isChosen: mode.id == model.mode
            ) { model.handle(.modeChosen(mode.id)) }
        case .insertLast(let text):
            ModeCell(
                title: BarCopy.insertLast, isLow: metrics.isLandscape, example: showsExample ? text : nil,
                symbol: showsExample ? nil : "clock", isChosen: false
            ) { model.handle(.insertLastTapped) }
        }
    }
}

private struct ModeCell: View {
    let title: String
    /// On its side the phone has just enough room for two lines of the example.
    let isLow: Bool
    let example: String?
    let symbol: String?
    let isChosen: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: isLow ? Tokens.Space.optical : Tokens.Space.unit) {
                HStack(spacing: example == nil ? Tokens.Space.tight : Tokens.Space.optical) {
                    if example == nil { sign }
                    Text(title)
                        .font(.system(size: isLow ? Tokens.Size.barTextLandscape : Tokens.Size.barTextFull, weight: .medium))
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
            .padding(.horizontal, Tokens.Space.small).padding(.vertical, example == nil ? 0 : isLow ? Tokens.Space.unit : Tokens.Space.small)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: example == nil ? .center : .topLeading)
            .background(isChosen ? Palette.tileChosen : Palette.tile, in: .rect(cornerRadius: Tokens.Size.keyRadius))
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
        .padding(.top, metrics.size == .full ? Tokens.Space.gap : 0)
    }

    /// Without `ForEach`, for the same reason as in `SuggestionRow`.
    @ViewBuilder private var steps: some View {
        FullAccessStep(index: 0)
        FullAccessStep(index: 1)
        FullAccessStep(index: 2)
    }
}

private struct FullAccessStep: View {
    let index: Int

    var body: some View {
        HStack(spacing: Tokens.Space.gap) {
            Text("\(index + 1)").font(.system(size: Tokens.Size.barSmallText, weight: .medium)).monospacedDigit()
                .frame(width: Tokens.Space.section, height: Tokens.Space.section)
                .background(Palette.tile, in: .circle)
            Text(BarCopy.fullAccessSteps[index]).font(.system(size: Tokens.Size.barTextFull))
                .lineLimit(1).minimumScaleFactor(0.7)
        }
        .accessibilityElement(children: .combine)
    }
}
