import InflectCore
import SwiftUI

/// The threads that wait for the user, in the menu bar popover. A click opens the thread. It leaves by
/// itself once somebody answered.
struct WaitingThreads: View {
    @Environment(Store.self) private var store
    @State private var hover: String?
    let items: [HelperItem]
    private static let most = 3

    var body: some View {
        let shown = items.prefix(Self.most)
        VStack(alignment: .leading, spacing: Space.small) {
            HStack(spacing: Space.small) {
                Text(CoreCopy.helperWaiting).groupName()
                Spacer()
                if items.count > shown.count {
                    Text(helperMore(count: UInt64(items.count - shown.count))).font(Type.body).muted()
                }
            }.padding(.horizontal, Space.unit)
            Card {
                ForEach(shown, id: \.id) { item in
                    if item.id != shown.first?.id { Rule() }
                    row(item)
                }
            }
        }
    }

    private func row(_ item: HelperItem) -> some View {
        let points = hover == item.id
        let time = Date(timeIntervalSince1970: Double(item.time) / 1000).formatted(date: .omitted, time: .shortened)
        return Button { store.askHelper(.open(item.id)) } label: {
            HStack(spacing: Space.inset) {
                VStack(alignment: .leading, spacing: Space.optical) {
                    Text(verbatim: item.title).lineLimit(1)
                    if !item.line.isEmpty { Text(verbatim: item.line).lineLimit(1).muted() }
                }.frame(maxWidth: .infinity, alignment: .leading)
                Text(time).monospacedDigit().muted().fixedSize().opacity(points ? 0 : 1)
                    .overlay(alignment: .trailing) {
                        Image(systemName: "arrow.up.forward").foregroundStyle(Onset.secondary).opacity(points ? 1 : 0)
                    }
            }.font(Type.body).padding(.horizontal, Space.gap).padding(.vertical, Space.small).frame(minHeight: Space.setup)
                .contentShape(Rectangle())
        }.buttonStyle(.row)
            .onHover { inside in
                if inside { hover = item.id } else if hover == item.id { hover = nil }
            }
            .motion(points, curve: Motion.pointer)
            .accessibilityElement(children: .ignore)
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel(Text(verbatim: "\(item.title) \(CoreCopy.helperWaits). \(item.line)"))
            .accessibilityHint(CoreCopy.helperOpen)
            .help(Text(verbatim: [item.place, item.title, item.line].filter { !$0.isEmpty }.joined(separator: "\n")))
    }
}

/// T3 Code in Settings: the connected machines, and which alerts they give.
struct HelperGroup: View {
    @Environment(Store.self) private var store
    @State private var connecting = false
    @State private var again: HelperMachine?
    @State private var leaving: HelperMachine?

    var body: some View {
        let helper = store.helper
        let machines = helper.view.machines
        CardGroup(SettingMeta.groupLabel("helper.waiting"), about: machines.isEmpty ? nil : CoreCopy.helperAbout) {
            switch helper.support {
            case .oldSystem: SettingRow("T3 Code", help: CoreCopy.helperOldSystem) {}
            case .notBuilt: SettingRow("T3 Code", help: CoreCopy.helperNotBuilt) {}
            case .ready:
                ForEach(machines, id: \.server) { machine in
                    row(machine)
                    Rule()
                }
                SettingRow(machines.isEmpty ? CoreCopy.helperConnectTitle : CoreCopy.helperConnectAnother,
                           help: helper.view.notRevoked ? CoreCopy.helperNotRevoked : machines.isEmpty ? CoreCopy.helperAbout : nil) {
                    Button(CoreCopy.helperConnect) { connecting = true }.accessibilityIdentifier("helper.servers")
                }
                if !machines.isEmpty {
                    Rule()
                    SettingToggle("helper.waiting", store.binding(\.helper.waiting))
                    Rule()
                    SettingToggle("helper.finished", plain: true, store.binding(\.helper.finished))
                    Rule()
                    SettingToggle("helper.failed", plain: true, store.binding(\.helper.failed))
                }
            }
        }
        .motion(machines)
        .sheet(isPresented: $connecting) { HelperSheet() }
        .sheet(item: $again) { HelperSheet(address: $0.server) }
        .confirmationDialog(serviceDisconnectQuestion(name: leaving?.name ?? ""),
                            isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } }), presenting: leaving) { machine in
            Button(CoreCopy.serviceDisconnect, role: .destructive) { store.askHelper(.disconnect(machine.server)) }
        } message: { _ in Text(CoreCopy.helperDisconnectAbout) }
    }

    private func row(_ machine: HelperMachine) -> some View {
        HStack(spacing: Space.inset) {
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(verbatim: machine.name).font(Type.label).lineLimit(1)
                HStack(alignment: .firstTextBaseline, spacing: Space.tight) {
                    if machine.trouble {
                        Image(systemName: "exclamationmark.triangle").foregroundStyle(Onset.warning).accessibilityHidden(true)
                    }
                    Text(verbatim: machine.line).font(Type.body).muted()
                }
            }.fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: Space.small)
            if machine.needsSignIn { Button(CoreCopy.helperSignInAgain) { again = machine }.fixedSize() }
            Button(CoreCopy.serviceDisconnect) { leaving = machine }.buttonStyle(.quiet).fixedSize()
                .padding(.trailing, -Space.gap)
                .accessibilityLabel("\(CoreCopy.serviceDisconnect) \(machine.name)")
        }.padding(.horizontal, Space.row).padding(.vertical, Space.inset)
            .frame(maxWidth: .infinity, minHeight: LayoutSize.settingRowHelp)
    }
}

extension HelperMachine: @retroactive Identifiable { public var id: String { server } }

/// Connects a machine: its address, then the browser, then its name.
struct HelperSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State var address = ""

    private var given: String { address.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        let attempt = store.helper.view.attempt
        SheetPage(CoreCopy.helperConnectTitle) {
            switch attempt {
            case .asking: waiting(CoreCopy.helperAsking, nil)
            case .inBrowser: waiting(CoreCopy.helperInBrowser, CoreCopy.helperInBrowserAbout)
            case .done(let name):
                Label { Text(verbatim: helperConnected(name: name)) } icon: {
                    Image(systemName: "checkmark").foregroundStyle(Onset.success)
                }.font(Type.label)
                Text(CoreCopy.helperAbout).muted().fixedSize(horizontal: false, vertical: true)
            case .refused, nil:
                Text(CoreCopy.helperAddressAbout).muted().fixedSize(horizontal: false, vertical: true)
                LineField(CoreCopy.helperAddress, text: $address, example: CoreCopy.helperAddressExample)
                    .labeled(CoreCopy.helperAddress).onSubmit(connect)
                if case .refused(let why) = attempt {
                    Text(why).foregroundStyle(Onset.danger).fixedSize(horizontal: false, vertical: true)
                }
            }
        } buttons: {
            Spacer()
            switch attempt {
            case .asking, .inBrowser:
                Button("Cancel") { store.askHelper(.stopConnecting) }.keyboardShortcut(.cancelAction)
            case .done:
                Button("Done") { dismiss() }.buttonStyle(.main).keyboardShortcut(.defaultAction)
            case .refused, nil:
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(CoreCopy.serviceConnect, action: connect).buttonStyle(.main).keyboardShortcut(.defaultAction)
                    .disabled(given.isEmpty)
            }
        }
        .motion(attempt)
        .onDisappear { store.askHelper(.stopConnecting) }
    }

    private func waiting(_ title: String, _ about: String?) -> some View {
        HStack(alignment: .top, spacing: Space.gap) {
            ProgressView().controlSize(.small)
            VStack(alignment: .leading, spacing: Space.unit) {
                Text(title).font(Type.label)
                if let about { Text(about).muted().fixedSize(horizontal: false, vertical: true) }
            }
        }
    }

    private func connect() {
        if !given.isEmpty { store.askHelper(.connect(given)) }
    }
}
