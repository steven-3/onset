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
    /// The same for words that go into a note, which keeps them itself.
    func startNote(mode: String)
    /// The mode for the whole dictation, chosen while it runs.
    func change(mode: String)
    func stop()
    @discardableResult func cancel() -> String
    func dismiss()
}

extension Dictating {
    /// The keyboard writes the text itself when its bar shows another mode than the app was asked for.
    func change(mode: String) {}
    func startNote(mode: String) { start(mode: mode) }
}

extension DictationSession: Dictating {}
