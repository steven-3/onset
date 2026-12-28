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
            let rail = compact ? LayoutSize.compactRail : LayoutSize.rail + 2 * GlassToken.inset
            let margin = max(LayoutSize.pageMargin, (geometry.size.width - rail - LayoutSize.pageWidth + GlassToken.inset) / 2)
            HStack(spacing: 0) {
                Sidebar(compact: compact)
                    .glass(.sidebar, in: .rect(cornerRadius: GlassToken.sidebarRadius))
                    .padding(GlassToken.inset).frame(width: rail)
                content().id(store.section).transition(.opacity)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .environment(\.pageMargin, margin)
                    .padding(.leading, margin - GlassToken.inset).padding(.trailing, margin)
            }.background { WindowGlass(rail: rail) }.motion(store.section)
        }
    }
}

private struct Sidebar: View {
    @Environment(Store.self) private var store
    let compact: Bool

    var body: some View {
        VStack(alignment: compact ? .center : .leading, spacing: 0) {
            HStack(spacing: Space.small) {
                Brand(size: Space.menu)
                if !compact { Text("Onset").font(Type.intro.weight(DesignTokens.TypeWeight.semibold)) }
            }.padding(.horizontal, Space.small).padding(.top, Space.block + Space.inset)
            VStack(spacing: Space.optical) {
                ForEach(SectionName.allCases, id: \.self, content: row)
            }.padding(.top, Space.menu)
            Spacer(minLength: Space.small)
            state.padding(.horizontal, Space.inset)
        }.padding(.horizontal, Space.gap)
            .padding(.bottom, GlassToken.sidebarRise / 2)
            .background(alignment: .bottom) {
                BloodRise().frame(height: GlassToken.sidebarRise)
                    .opacity(GlassToken.sidebarRiseOpacity)
                    .mask(alignment: .bottom) {
                        // Let the dots climb the outside edge, leaving clear space under the status.
                        VStack(spacing: 0) {
                            HStack(spacing: 0) {
                                Spacer()
                                LinearGradient(colors: [.clear, .white], startPoint: .leading, endPoint: .trailing)
                                    .frame(width: compact ? Space.inset : Space.block)
                            }
                            Rectangle().frame(height: GlassToken.sidebarRise / 2 - Space.small)
                        }
                    }
            }.clipShape(.rect(cornerRadius: GlassToken.sidebarRadius))
    }

    private func row(_ item: SectionName) -> some View {
        let active = item == store.section
        return Button { store.section = item } label: {
            HStack(spacing: Space.inset) {
                Group {
                    if item == .buddy {
                        Image(nsImage: Buddy.idle.image).renderingMode(.template).resizable().scaledToFit()
                            .frame(width: Space.row, height: Space.row)
                    } else {
                        Image(systemName: item.symbol).font(Type.label.weight(DesignTokens.TypeWeight.medium))
                    }
                }.frame(width: Space.menu).foregroundStyle(active ? Onset.sidebarSymbol : Onset.navigation)
                if !compact {
                    Text(item.rawValue)
                        .font(Type.label.weight(active ? DesignTokens.TypeWeight.semibold : DesignTokens.TypeWeight.regular))
                    Spacer(minLength: 0)
                }
            }.foregroundStyle(active ? Onset.text : Onset.navigation)
                .padding(.horizontal, Space.inset).frame(maxWidth: .infinity, minHeight: LayoutSize.navRow)
                .background(active ? Onset.highlight : .clear, in: .rect(cornerRadius: Radius.row))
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
            if !compact { Text(hint).font(Type.body).foregroundStyle(Onset.navigation).oneLine(hint) }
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
            case .buddy: BuddyPage()
            case .settings: SettingsPage()
            }
        }
    }
}
