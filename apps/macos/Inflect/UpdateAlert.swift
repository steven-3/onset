import AppKit
import InflectCore

/// The pop-up of Check for Updates…: a standard alert that follows the updater. It is not modal, so
/// that this process goes on hearing from the resident one while it shows. `NSAlert` cannot change
/// its buttons, so each step gets an alert of its own in the same place.
final class UpdateAlert: NSObject {
    private let store: Store
    private let onClose: () -> Void
    private var alert = NSAlert()
    private var keys: Any?

    init(_ store: Store, onClose: @escaping () -> Void) {
        self.store = store
        self.onClose = onClose
        super.init()
        alert = make()
        window.center()
        bringForward()
        store.onUpdateStateChange = { [weak self] in self?.follow() }
        // Return presses the first button. Escape closes the alert, also when that button is Close,
        // and a button has room for one key only.
        keys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self, event.window === window, event.keyCode == 53 else { return event }
            close()
            return nil
        }
    }

    var window: NSWindow { alert.window }
    var title: String { alert.messageText }
    var detail: String { alert.informativeText }
    var buttons: [NSButton] { alert.buttons }
    /// Something is under way, and its progress bar shows.
    var runs: Bool { alert.accessoryView != nil }

    func bringForward() {
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    private func follow() {
        switch store.updateState {
        case .idle, .updated: close()
        default:
            let old = window
            alert = make()
            window.setFrameTopLeftPoint(NSPoint(x: old.frame.midX - window.frame.width / 2, y: old.frame.maxY))
            // A step that comes while the user is in another app or window takes no focus.
            if old.isKeyWindow { window.makeKeyAndOrderFront(nil) } else { window.order(.above, relativeTo: old.windowNumber) }
            old.orderOut(nil)
        }
    }

    private func make() -> NSAlert {
        let state = store.updateState
        let alert = NSAlert()
        (alert.messageText, alert.informativeText) = words(state)
        switch state {
        case .ready:
            add(CoreCopy.updateRestart, #selector(install), to: alert)
            add(CoreCopy.updateLater, #selector(close), to: alert)
        case .failed, .unsupportedSchema:
            alert.alertStyle = .warning
            add(CoreCopy.updateOpenReleases, #selector(openReleases), to: alert)
            add(CoreCopy.updateClose, #selector(close), to: alert)
        default:
            add(CoreCopy.updateClose, #selector(close), to: alert)
        }
        if state.busy {
            let bar = NSProgressIndicator(frame: NSRect(x: 0, y: 0, width: 220, height: 20))
            bar.isIndeterminate = true
            bar.startAnimation(nil)
            alert.accessoryView = bar
        }
        alert.layout()
        alert.window.animationBehavior = .none
        alert.window.hidesOnDeactivate = false
        return alert
    }

    private func words(_ state: UpdateState) -> (title: String, detail: String) {
        switch state {
        case .waitingToCheck: (updateLine(line: .checking), state.line)
        case .upToDate: (CoreCopy.updateCurrent, "Version " + store.buildInfo.summary)
        case .downloading: (state.line, CoreCopy.updateGoesOn)
        case .ready, .waitingToInstall, .applying: (state.line, CoreCopy.updateRestarts)
        // It is installed already.
        case .failed(.reopen, _): (state.line, "")
        case .failed, .unsupportedSchema: (CoreCopy.updateStuck, state.line)
        case .idle, .checking, .updated: (state.line, "")
        }
    }

    private func add(_ title: String, _ action: Selector, to alert: NSAlert) {
        let button = alert.addButton(withTitle: title)
        button.target = self
        button.action = action
    }

    @objc private func install() { store.restartToUpdate() }
    @objc private func openReleases() {
        switch store.updateState {
        case .failed(_, let releases), .unsupportedSchema(_, let releases):
            if let url = URL(string: releases) { NSWorkspace.shared.open(url) }
        default: break
        }
        close()
    }
    /// Only the pop-up goes. The updater carries on.
    @objc private func close() {
        store.onUpdateStateChange = nil
        if let keys { NSEvent.removeMonitor(keys) }
        keys = nil
        window.orderOut(nil)
        onClose()
    }
}
