/// Why a dictation has no words, and the one thing to do about it.
struct TalkNotice: Equatable {
    enum Action { case dictate, openSettings, download }

    var symbol = "waveform"
    var title: String
    var line: String
    var button = "Dictate"
    var action = Action.dictate

    init(_ problem: ListeningProblem, language: String) {
        switch problem {
        case .microphoneDenied:
            (symbol, title, line) = ("mic.slash", "Microphone is off", "Turn it on for Onset in Settings.")
            (button, action) = ("Open Settings", .openSettings)
        case .languageUnavailable:
            (symbol, title, line) = ("arrow.down.circle", "\(language) is not ready", "Download it once.")
            (button, action) = ("Download", .download)
        case .silent, .interrupted:
            (title, line) = ("Nothing heard", "Check the microphone, then try again.")
        case .speechUnavailable:
            (title, line) = ("Speech recognition stopped", "Try again.")
        case .failed, .needsApp, .fullAccessNeeded:
            (symbol, title, line) = ("mic.slash", "Could not open the microphone", "Close other apps that use it, then try again.")
        }
    }
}
