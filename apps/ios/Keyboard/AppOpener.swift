import UIKit

/// Opens the Onset app or its page in Settings. An extension has no application object of its own.
/// Apple’s way for a keyboard to open its containing app is to ask the one at the end of the
/// responder chain (developer.apple.com/forums/thread/812091).
struct AppOpener {
    let start: () -> UIResponder?

    func open(_ destination: Destination) {
        guard let url = destination.url ?? URL(string: UIApplication.openSettingsURLString) else { return }
        var responder = start()
        while let next = responder {
            if let application = next as? UIApplication {
                return application.open(url, options: [:], completionHandler: nil)
            }
            responder = next.next
        }
    }
}
