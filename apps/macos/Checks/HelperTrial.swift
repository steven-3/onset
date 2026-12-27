#if WALKTHROUGH
import AppKit

extension HelperAgent {
    /// A trial against a T3 Code of one's own, driven by lines on the input, also behind the lock
    /// screen: `Onset --helper-trial --print-pages --alerts-while-locked --pretend-notch`.
    /// Each button of an alert goes the way a click goes.
    func obeyInput(_ dictate: @escaping @MainActor @Sendable (Bool) -> Void) {
        FileHandle.standardInput.readabilityHandler = { [weak self] file in
            let bytes = file.availableData
            if bytes.isEmpty { file.readabilityHandler = nil }
            for line in String(decoding: bytes, as: UTF8.self).split(separator: "\n") {
                let words = line.split(separator: " ", maxSplits: 1).map(String.init)
                DispatchQueue.main.async {
                    switch (words[0], words.dropFirst().first) {
                    case ("connect", let address?): self?.request(.connect(address))
                    case ("disconnect", let server?): self?.request(.disconnect(server))
                    case ("press", let name?): Self.press(name)
                    case ("dictate", let on?): dictate(on == "on")
                    case ("menu", _): self?.openMenu?()
                    case ("card", _): print("CARD", NSApp.windows.first { $0.isVisible && $0.contentView is PillView }?.contentView?.accessibilityLabel() ?? "none")
                    default: break
                    }
                    print("DID", line)
                }
            }
        }
    }

    private static func press(_ name: String) {
        let bar = NSApp.windows.first { $0.isVisible && $0.contentView is PillView }
        guard let bar, let button = bar.contentView?.subviews.first(where: { $0.accessibilityLabel() == name }) else { return print("NO BUTTON", name) }
        let center = button.convert(CGPoint(x: button.bounds.midX, y: button.bounds.midY), to: nil)
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            bar.sendEvent(NSEvent.mouseEvent(with: type, location: center, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                             windowNumber: bar.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!)
        }
    }
}
#endif
