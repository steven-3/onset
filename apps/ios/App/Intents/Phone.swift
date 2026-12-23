import UIKit

/// What Onset needs from UIKit outside its screens.
enum Phone {
    /// Whether the text is on the clipboard. iOS says nothing when it refuses, which it may do
    /// while the app is in the background, but its counter stands still.
    @discardableResult
    static func copy(_ text: String) -> Bool {
        let before = UIPasteboard.general.changeCount
        UIPasteboard.general.string = text
        return UIPasteboard.general.changeCount != before
    }

    /// Time to finish after the microphone closed in the background. Call the answer when done.
    static func stayAwake(_ timeIsUp: @escaping () -> Void) -> () -> Void {
        var task = UIBackgroundTaskIdentifier.invalid
        let end = {
            guard task != .invalid else { return }
            UIApplication.shared.endBackgroundTask(task)
            task = .invalid
        }
        task = UIApplication.shared.beginBackgroundTask(withName: "Finish dictation") {
            timeIsUp()
            end()
        }
        return end
    }
}
