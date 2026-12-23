import UIKit

/// The two things the listener needs from UIKit.
enum Phone {
    /// Whether the text is on the clipboard. iOS says nothing when it refuses, which it may do
    /// while the app is in the background, but its counter stands still.
    static func copy(_ text: String) -> Bool {
        let before = UIPasteboard.general.changeCount
        UIPasteboard.general.string = text
        return UIPasteboard.general.changeCount != before
    }

    /// Time to finish after the microphone closed in the background. Call the answer when done.
    static func stayAwake() -> () -> Void {
        var task = UIBackgroundTaskIdentifier.invalid
        let end = {
            guard task != .invalid else { return }
            UIApplication.shared.endBackgroundTask(task)
            task = .invalid
        }
        task = UIApplication.shared.beginBackgroundTask(withName: "Finish dictation") { end() }
        return end
    }
}
