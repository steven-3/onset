import Foundation

/// What Onset says outside the keyboard.
enum OutsideWords {
    static let dictate = "Dictate"
    static let stop = "Stop"
    static let stopAndCopy = "Stop and copy"
    static let cancel = "Cancel"
    static let done = "Done"
    static let close = "Close"
    static let openSettings = "Open Settings"

    static let starting = "Starting…"
    static let howToPaste = "Hold the text field, then tap Paste."
    static let tapToCopy = "Tap to copy"
    static let textReady = "Your text is ready."
    static let nothingHeard = "Nothing heard"
    static let checkMicrophone = "Check the microphone, then try again."
    static let couldNotListen = "Onset couldn’t listen"
    static let openToTryAgain = "Tap to open Onset."
    static let stopped = "Onset stopped"
    static let tapForWords = "Tap to see your words in Onset."

    static let handoffListening = "Listening.\nSwipe back to your app."
    static let howToGoBack = "Swipe right along the bottom edge."
    static let handoffListeningLine = "Keep talking. Your words will be there."
    static let handoffStartingLine = "Stay here until Onset is listening."
    static let handoffReady = "Your words are ready.\nSwipe back to your app."
    static let handoffReadyLine = "The Onset keyboard will insert them."
    static let handoffPrivateLine = "The Onset keyboard will insert them. After a minute they are gone."
    static let microphoneOff = "Microphone is off"
    static let microphoneOffLine = "Turn it on for Onset in Settings."
    static let interrupted = "Interrupted"
    static let interruptedLine = "Something else used the microphone."
    static let noLanguage = "This language isn’t ready"
    static let noLanguageLine = "Download it in Onset’s settings."
    static let cancelHint = "Removes these words."
    static let liveWords = "Live words"
}
