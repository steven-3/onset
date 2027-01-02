import Foundation

/// The recognizer and the microphone to use. A debug build started with a script gets the made-up
/// ones, for screenshots, UI tests and the simulator, which has neither.
enum SpeechParts {
    static func recognizer() -> any Recognizer {
        #if DEBUG
        if let script = SpeechScript.current { return ScriptedRecognizer(script) }
        #endif
        return AppleRecognizer()
    }

    /// For "Write only my voice".
    static func ownVoice(_ preferences: Preferences) -> OwnVoice? {
        preferences.ownVoice ? OwnVoice(isWanted: { preferences.ownVoice }) : nil
    }

    static func microphone(_ real: @autoclosure () -> any AudioSource) -> any AudioSource {
        #if DEBUG
        if SpeechScript.current != nil { return ScriptedMicrophone() }
        #endif
        return real()
    }
}
