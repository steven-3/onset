import AppKit
import InflectCore

enum Links {
    static let releases = URL(string: releasesPageUrl())
    static let repository = (Bundle.main.object(forInfoDictionaryKey: "RepositoryURL") as? String).flatMap(URL.init(string:))
        ?? releases?.deletingLastPathComponent()
    static let help = repository.flatMap { URL(string: "#readme", relativeTo: $0)?.absoluteURL }
}

/// The menu bar of the process that owns the window. Items without a target follow the responder
/// chain, so AppKit enables Close, Copy, Minimize and the rest. The items with this target are
/// enabled in `validateMenuItem`.
final class MainMenu: NSObject, NSMenuItemValidation {
    private unowned let app: Application
    init(_ app: Application) { self.app = app }

    func install() {
        let bar = NSMenu()
        func menu(_ title: String, _ items: [NSMenuItem]) -> NSMenu {
            let child = NSMenu(title: title)
            child.items = items
            bar.addItem(withTitle: title, action: nil, keyEquivalent: "").submenu = child
            return child
        }
        let services = NSMenu(title: "Services")
        let servicesItem = item("Services", nil)
        servicesItem.submenu = services
        _ = menu("Onset", [
            own("About Onset", #selector(about)),
            own("Check for Updates…", #selector(checkForUpdates)),
            .separator(),
            own("Settings…", #selector(settings), ","),
            .separator(),
            servicesItem,
            .separator(),
            item("Hide Onset", #selector(NSApplication.hide(_:)), "h"),
            item("Hide Others", #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option]),
            item("Show All", #selector(NSApplication.unhideAllApplications(_:))),
            .separator(),
            item("Quit Onset", #selector(NSApplication.terminate(_:)), "q")
        ])
        _ = menu("File", [item("Close", #selector(NSWindow.performClose(_:)), "w")])
        _ = menu("Edit", [
            item("Undo", Selector(("undo:")), "z"),
            item("Redo", Selector(("redo:")), "z", [.command, .shift]),
            .separator(),
            item("Cut", #selector(NSText.cut(_:)), "x"),
            item("Copy", #selector(NSText.copy(_:)), "c"),
            item("Paste", #selector(NSText.paste(_:)), "v"),
            item("Select All", #selector(NSText.selectAll(_:)), "a"),
            .separator(),
            own("Find in History", #selector(find), "f")
        ])
        let pages = SectionName.allCases.enumerated().map { index, section in
            // Command-comma is Settings… in the Onset menu.
            let page = own(section.rawValue, #selector(show(_:)), section == .settings ? "" : String(index + 1))
            page.tag = index
            return page
        }
        _ = menu("View", pages + [.separator(), own("Hide Sidebar", #selector(toggleSidebar), "s", [.command, .control])])
        NSApp.windowsMenu = menu("Window", [
            item("Minimize", #selector(NSWindow.performMiniaturize(_:)), "m"),
            item("Zoom", #selector(NSWindow.performZoom(_:))),
            .separator(),
            item("Bring All to Front", #selector(NSApplication.arrangeInFront(_:)))
        ])
        NSApp.helpMenu = menu("Help", [
            own("Onset Help", #selector(help), "?"),
            own("Onset Releases", #selector(releases)),
            .separator(),
            own("Run Setup…", #selector(setup))
        ])
        NSApp.servicesMenu = services
        NSApp.mainMenu = bar
    }

    private func item(_ title: String, _ action: Selector?, _ key: String = "",
                      _ modifiers: NSEvent.ModifierFlags = .command) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        if !key.isEmpty { item.keyEquivalentModifierMask = modifiers }
        return item
    }
    private func own(_ title: String, _ action: Selector, _ key: String = "",
                     _ modifiers: NSEvent.ModifierFlags = .command) -> NSMenuItem {
        let own = item(title, action, key, modifiers)
        own.target = self
        return own
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(show(_:)):
            item.state = app.workspace?.section == SectionName.allCases[item.tag] ? .on : .off
            return app.canNavigate
        case #selector(find): return app.canNavigate && app.workspace?.history.isEmpty == false
        case #selector(toggleSidebar):
            item.title = app.workspace?.sidebar == false ? "Show Sidebar" : "Hide Sidebar"
            return app.canNavigate && app.workspace != nil && (app.window?.frame.width ?? 0) >= LayoutSize.window.width
        case #selector(settings), #selector(setup): return app.canNavigate
        // An update restarts Onset, and that would end a setup half way.
        case #selector(checkForUpdates): return !app.showingSetup
        case #selector(help): return Links.help != nil
        case #selector(releases): return Links.releases != nil
        default: return true
        }
    }

    @objc private func about() {
        let info = BuildInfo(InflectCore.buildInfo())
        NSApp.orderFrontStandardAboutPanel(options: [
            .applicationVersion: info.version, .version: info.isDev ? info.channelLabel : String(info.build)
        ])
    }
    @objc private func checkForUpdates() { app.checkForUpdates() }
    @objc private func settings() { app.open(.settings) }
    @objc private func show(_ item: NSMenuItem) { app.open(SectionName.allCases[item.tag]) }
    @objc private func find() {
        app.open(.history)
        app.workspace?.findInHistory = true
    }
    @objc private func toggleSidebar() { app.workspace?.sidebar.toggle() }
    @objc private func setup() { app.openSetup() }
    @objc private func help() { if let url = Links.help { NSWorkspace.shared.open(url) } }
    @objc private func releases() { if let url = Links.releases { NSWorkspace.shared.open(url) } }
}
