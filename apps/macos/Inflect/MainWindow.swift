import SwiftUI

struct MainWindow<Content: View>: View {
    @ViewBuilder let content: () -> Content
    @Environment(Store.self) private var store
    @State private var sidebar = true

    var body: some View {
        GeometryReader { geometry in
            let compact = geometry.size.width < LayoutSize.window.width || !sidebar
            HStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 0) {
                    HStack {
                        Spacer()
                        if !compact { sidebarToggle }
                    }.frame(height: Space.block).padding(.trailing, Space.small)
                    HStack(spacing: Space.small) {
                        if !sidebar && geometry.size.width >= LayoutSize.window.width { sidebarToggle }
                        else {
                            Brand(size: Space.section)
                            if !compact { Text("Onset").font(Type.blocker).tracking(-TypeSize.blocker * 0.03) }
                        }
                    }.padding(.leading, Space.inset).frame(height: WorkspaceSize.brand)
                    VStack(spacing: Space.unit) {
                        ForEach(SectionName.allCases.dropLast(), id: \.self) { item in
                            if item == .models {
                                Group {
                                    if compact { Rule() }
                                    else { Text("Engine").captionLabel().padding(.leading, Space.gap) }
                                }.frame(maxWidth: .infinity, minHeight: LayoutSize.control, alignment: .leading)
                            }
                            row(item, compact: compact)
                        }
                    }.padding(.top, Space.row)
                    Spacer(minLength: Space.small)
                    row(.settings, compact: compact).padding(.bottom, Space.gap)
                    Rule().padding(.horizontal, Space.small)
                    HStack(spacing: Space.small) {
                        Image(systemName: store.ready ? "checkmark.circle" : "info.circle").muted().accessibilityHidden(true)
                        if !compact {
                            Text(store.availability).font(Type.small.weight(.medium)).foregroundStyle(Onset.secondary)
                            Spacer()
                            if store.ready {
                                Image(systemName: "lock").font(Type.small).muted().padding(.trailing, Space.inset)
                                    .help("Speech recognition runs on this Mac.")
                            }
                        }
                    }.frame(height: Space.setup).padding(.leading, Space.gap)
                        .accessibilityElement(children: .ignore).accessibilityLabel(store.availability)
                    if !compact {
                        let name = store.activeModel?.name ?? "No speech model"
                        Text(name).font(Type.small).muted().oneLine(name).padding(.horizontal, Space.inset)
                    }
                }.padding(.horizontal, Space.inset).padding(.bottom, Space.section)
                    .frame(width: compact ? LayoutSize.compactRail : LayoutSize.rail)
                    .background(Onset.rail)
                content().id(store.section).transition(.opacity)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .padding(.horizontal, Space.page)
            }.motion(store.section).motion(sidebar)
        }.background(Onset.canvas)
    }

    private var sidebarToggle: some View {
        Button { sidebar.toggle() } label: {
            Image(systemName: "sidebar.left").frame(width: LayoutSize.target, height: LayoutSize.target)
        }.buttonStyle(QuietButton()).muted().accessibilityLabel(sidebar ? "Hide sidebar" : "Show sidebar")
    }

    private func row(_ item: SectionName, compact: Bool) -> some View {
        let active = item == store.section
        return Button { store.section = item } label: {
            HStack(spacing: Space.inset) {
                Image(systemName: item.symbol).font(Type.entry).frame(width: Space.menu)
                    .foregroundStyle(active ? Onset.text : Onset.muted)
                if !compact {
                    Text(item.rawValue).font(Type.label.weight(active ? .semibold : .regular))
                        .foregroundStyle(active ? Onset.text : Onset.secondary)
                    Spacer(minLength: 0)
                }
            }.padding(.leading, Space.inset).frame(maxWidth: .infinity, minHeight: LayoutSize.primary, alignment: .leading)
                .contentShape(Rectangle())
                .selectionFill(active)
        }.buttonStyle(QuietButton()).accessibilityAddTraits(active ? .isSelected : [])
            .accessibilityLabel(item.rawValue).help(item.rawValue)
    }
}

struct Workspace: View {
    @Environment(Store.self) private var store
    var correcting = false
    var editing: Mode?
    var preset = ProviderPreset.builtin
    var connection: ConnectionVerdict?

    var body: some View {
        MainWindow {
            switch store.section {
            case .history: HistoryPage(fix: correcting)
            case .modes: ModesPage(edit: editing)
            case .vocabulary: VocabularyPage()
            case .models: ModelsPage()
            case .providers: ProvidersPage(preset: preset, example: connection)
            case .settings:
                GeometryReader { geometry in
                    SettingsPage(compact: geometry.size.height < LayoutSize.window.height)
                }
            }
        }
    }
}
