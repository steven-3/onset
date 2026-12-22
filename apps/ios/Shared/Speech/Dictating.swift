import Foundation

/// A dictation as the bar and the app screen see it. `DictationSession` listens in this process.
/// `RemoteSession` shows the one the Onset app is running for the keyboard.
protocol Dictating: AnyObject {
    var phase: DictationSession.Phase { get }
    var words: HeardWords { get }
    var levels: [Float] { get }
    var seconds: Double { get }
    var isActive: Bool { get }
    var onWords: ((String) -> Void)? { get set }
    /// Called once per dictation that was not cancelled. An empty `heard` means nothing was said.
    var onFinish: ((DictationResult) -> Void)? { get set }

    func start(mode: String)
    func stop()
    @discardableResult func cancel() -> String
    func dismiss()
}

extension DictationSession: Dictating {}
