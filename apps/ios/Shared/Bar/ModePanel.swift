import OnsetText
import SwiftUI

/// The modes in the place of the keys, and Insert last after them.
struct ModePanel: View {
    let model: BarModel
    let metrics: BarMetrics
    let width: CGFloat

    private enum Cell: Identifiable {
        case mode(ModeInfo), insertLast(String)
        var id: String { if case .mode(let mode) = self { mode.id } else { "insert-last" } }
    }

    var body: some View {
        let cells = ModeList.all.map(Cell.mode) + (model.lastText.map { [.insertLast($0)] } ?? [])
        // Compact in landscape has room for one row.
        let rows = metrics.isLandscape && metrics.size == .compact ? 1 : 2
        let columns = rows == 1 ? 6 : 3
        let (across, down) = (Tokens.Size.keyGap, metrics.isLandscape ? 8 : Tokens.Size.rowGap)
        let cellWidth = (width - across * CGFloat(columns - 1)) / CGFloat(columns)
        let above = metrics.stripHeight(isTall: false) - metrics.top - metrics.barHeight
        let cellHeight = (metrics.keysHeight - above - 4 - down * CGFloat(rows - 1)) / CGFloat(rows)
        let pages = stride(from: 0, to: cells.count, by: rows * columns).map { Array(cells[$0..<min($0 + rows * columns, cells.count)]) }

        ScrollView(.horizontal) {
            HStack(alignment: .top, spacing: across) {
                ForEach(Array(pages.enumerated()), id: \.offset) { _, page in
                    LazyVGrid(
                        columns: Array(repeating: GridItem(.fixed(cellWidth), spacing: across), count: columns),
                        spacing: down
                    ) {
                        ForEach(page) { cell in button(cell).frame(height: cellHeight) }
                    }
                    .frame(width: width)
                }
            }
            .scrollTargetLayout()
        }
        .scrollTargetBehavior(.viewAligned)
        .scrollDisabled(pages.count < 2).scrollIndicators(.hidden)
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
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    if let symbol { Image(systemName: symbol).font(.system(size: 14, weight: .semibold)) }
                    Text(title).font(.system(size: 17, weight: example == nil ? .medium : .semibold))
                        .lineLimit(1).minimumScaleFactor(0.8)
                }
                if let example {
                    Text(example).font(.system(size: 13)).foregroundStyle(.secondary)
                        .lineLimit(4).multilineTextAlignment(.leading)
                }
            }
            .padding(.horizontal, 9).padding(.vertical, example == nil ? 0 : 8)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: example == nil ? .center : .topLeading)
            .background(isChosen ? Palette.keyPressed : Palette.key, in: .rect(cornerRadius: Tokens.Size.keyRadius))
            .contentShape(Rectangle())
        }
        .buttonStyle(PressStyle())
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}

/// How to turn on Full Access, in the place of the keys: iOS may refuse to open Settings from here.
struct FullAccessSteps: View {
    let metrics: BarMetrics

    var body: some View {
        ViewThatFits(in: .vertical) {
            VStack(alignment: .leading, spacing: 11) { steps }
            HStack(spacing: 14) { steps }
        }
        .padding(.leading, 10)
        .frame(maxWidth: .infinity, maxHeight: metrics.size == .full ? nil : .infinity, alignment: .leading)
        .padding(.top, metrics.size == .full && !metrics.isLandscape ? 16 : 0)
    }

    private var steps: some View {
        ForEach(Array(BarCopy.fullAccessSteps.enumerated()), id: \.offset) { index, step in
            HStack(spacing: 11) {
                Text("\(index + 1)").font(.system(size: 13, weight: .semibold))
                    .frame(width: 22, height: 22).background(Palette.key, in: .circle)
                Text(step).font(.system(size: 16)).lineLimit(1).minimumScaleFactor(0.7)
            }
            .accessibilityElement(children: .combine)
        }
    }
}
