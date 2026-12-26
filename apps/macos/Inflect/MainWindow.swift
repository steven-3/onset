import InflectCore
import SwiftUI

/// The sidebar and a page beside it. The page is as wide as the design says and stays in the middle of
/// a wider window.
struct MainWindow<Content: View>: View {
    @ViewBuilder let content: () -> Content
    @Environment(Store.self) private var store

    var body: some View {
        GeometryReader { geometry in
            let compact = geometry.size.width < LayoutSize.window.width || !store.sidebar
            let rail = compact ? LayoutSize.compactRail : LayoutSize.rail
            let margin = max(LayoutSize.pageMargin, (geometry.size.width - rail - LayoutSize.pageWidth) / 2)
            HStack(spacing: 0) {
                Sidebar(compact: compact).frame(width: rail).background(Onset.rail)
                    .overlay(alignment: .trailing) { Onset.edge.frame(width: Space.hairline).accessibilityHidden(true) }
                content().id(store.section).transition(.opacity)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .environment(\.pageMargin, margin)
                    .padding(.horizontal, margin)
            }.motion(store.section).motion(store.sidebar)
        }.background(Onset.canvas)
    }
}

private struct Sidebar: View {
    @Environment(Store.self) private var store
    let compact: Bool

    var body: some View {
        VStack(alignment: compact ? .center : .leading, spacing: 0) {
            HStack(spacing: Space.small) {
                Brand(size: TypeSize.blocker)
                if !compact { Text("Onset").font(Type.intro.weight(DesignTokens.TypeWeight.semibold)) }
            }.frame(height: Space.group).padding(.horizontal, Space.gap).padding(.top, Space.block)
            VStack(spacing: Space.optical) {
                ForEach(SectionName.allCases, id: \.self, content: row)
            }.padding(.top, Space.menu)
            Spacer(minLength: Space.small)
            state.padding(.horizontal, Space.gap)
        }.padding(.horizontal, Space.gap).padding(.bottom, Space.menu)
    }

    private func row(_ item: SectionName) -> some View {
        let active = item == store.section
        return Button { store.section = item } label: {
            HStack(spacing: Space.small) {
                Image(systemName: item.symbol).font(Type.label).frame(width: Space.menu)
                if !compact {
                    Text(item.rawValue)
                        .font(Type.label.weight(active ? DesignTokens.TypeWeight.medium : DesignTokens.TypeWeight.regular))
                    Spacer(minLength: 0)
                }
            }.foregroundStyle(active ? Onset.text : Onset.secondary)
                .padding(.horizontal, Space.gap).frame(maxWidth: .infinity, minHeight: LayoutSize.navRow)
                .background(active ? Onset.selection : .clear, in: .rect(cornerRadius: Radius.row))
        }.buttonStyle(.row).accessibilityAddTraits(active ? .isSelected : [])
            .accessibilityLabel(item.rawValue).help(compact ? item.rawValue : "")
    }

    private var state: some View {
        let hint = shortcutHint(shortcut: store.settings.hotkey.display, activation: store.settings.activation)
        return VStack(alignment: .leading, spacing: Space.unit) {
            HStack(spacing: Space.small) {
                StatusDot(color: store.stateColor)
                if !compact { Text(store.availability).font(Type.control) }
            }
            if !compact { Text(hint).font(Type.body).muted().oneLine(hint) }
        }.help(compact ? "\(store.availability). \(hint)" : "")
            .accessibilityElement(children: .ignore).accessibilityLabel(store.availability).accessibilityValue(hint)
    }
}

extension Store {
    /// The colour of the dot beside `availability`.
    var stateColor: Color {
        if paused { return Onset.muted }
        switch status {
        case .ready: return Onset.success
        case .recording: return Onset.recording
        case .needsPermission, .noModel: return Onset.warning
        default: return Onset.muted
        }
    }
}

struct Workspace: View {
    @Environment(Store.self) private var store
    var correcting = false

    var body: some View {
        MainWindow {
            switch store.section {
            case .history: HistoryPage(fix: correcting)
            case .modes: ModesPage()
            case .vocabulary: VocabularyPage()
            case .models: ModelsPage()
            case .settings: SettingsPage()
            }
        }
    }
}
