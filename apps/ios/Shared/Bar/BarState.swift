import CoreGraphics
import Foundation

/// How a running dictation is held and shown.
struct Talk: Equatable, Sendable {
    /// The finger is still on Dictate, and lifting it ends the dictation.
    var isHeld = false
    /// The live words show in the bar, because they cannot go into the text field.
    var wordsInBar = false
}

/// Everything the bar can be. `BarModel` is the only one who changes it.
enum BarState: Equatable, Sendable {
    case rest
    /// The microphone is opening. Nothing said now is heard yet.
    case opening(Talk, isSlow: Bool = false)
    case listening(Talk)
    /// The microphone is closed and the words are being cleaned.
    case finishing(isSlow: Bool = false)
    case inserted(wasInterrupted: Bool = false)
    case undoable
    case cancelled(showsMode: Bool = false)
    /// `didNotOpen`: the user asked for the app or for Settings, and iOS did not bring it up.
    case notice(Notice, didNotOpen: Bool = false)
    case fullAccessSteps

    /// The running dictation, while the microphone is open or opening.
    var talk: Talk? {
        switch self {
        case .opening(let talk, _), .listening(let talk): talk
        default: nil
        }
    }

    var isListening: Bool { if case .listening = self { true } else { false } }
    var isFinishing: Bool { if case .finishing = self { true } else { false } }
    var isTall: Bool { talk?.wordsInBar == true }

    /// The piece beside the bar that takes the last step back.
    var side: SidePiece? {
        switch self {
        case .inserted, .undoable: .undo
        case .cancelled: .restore
        default: nil
        }
    }
}

enum SidePiece: Equatable, Sendable { case undo, restore }

/// Something the user has to know or do, in the place of the bar.
enum Notice: Equatable, Sendable {
    case needsFullAccess
    case microphoneNotAsked
    case microphoneDenied
    case microphoneBusy
    /// The keyboard cannot open a microphone here. The app can.
    case cannotRecord
    /// The recognizer gave up before the first word.
    case recognizerFailed
    case nothingHeard
    case languageMissing
    /// Words that are not in the text field. `afterClosing`: the keyboard went away meanwhile.
    case wordsSafe(afterClosing: Bool)
    /// A name the user put right in the text field is in the vocabulary now.
    case learned(LearnedName)

    init(_ problem: ListeningProblem, heardSound: Bool, neverAsked: Bool) {
        self = switch problem {
        case .fullAccessNeeded: .needsFullAccess
        case .microphoneDenied: neverAsked ? .microphoneNotAsked : .microphoneDenied
        case .needsApp: .cannotRecord
        case .silent: .nothingHeard
        case .interrupted: heardSound ? .nothingHeard : .microphoneBusy
        case .languageUnavailable: .languageMissing
        case .speechUnavailable, .failed: .recognizerFailed
        }
    }

    enum Button: Equatable, Sendable { case showSteps, open(Destination), dictate, insert, forget(LearnedName) }

    var button: Button? {
        switch self {
        case .needsFullAccess: .showSteps
        case .microphoneNotAsked: .open(.microphone)
        case .microphoneDenied: .open(.settings)
        case .cannotRecord: .open(.dictation)
        case .languageMissing: .open(.language)
        case .microphoneBusy, .recognizerFailed, .nothingHeard: .dictate
        case .wordsSafe: .insert
        case .learned(let learned): .forget(learned)
        }
    }
}

/// Where a button of the keyboard may lead. Everything but Settings is a page of the Onset app.
enum Destination: String, Equatable, Sendable {
    case settings, microphone, dictation, language
    /// Dictation for a field whose words nobody may keep.
    case privateDictation

    /// The app’s page, such as onset://language. Settings has an address of its own.
    var url: URL? {
        switch self {
        case .settings: nil
        // The mode is in the settings both share.
        case .dictation: OutsideLink.listen(mode: nil).url
        case .privateDictation: OutsideLink.listen(mode: nil, isPrivate: true).url
        case .microphone, .language: URL(string: "onset://\(rawValue)")
        }
    }

    init?(_ url: URL) {
        guard url.scheme == "onset", let page = url.host().flatMap(Self.init(rawValue:)), [.microphone, .language].contains(page)
        else { return nil }
        self = page
    }
}

/// What happened to the bar.
enum BarEvent: Equatable, Sendable {
    /// The keyboard is on screen.
    case appeared(hasFullAccess: Bool)
    case hidden
    /// A finger on Dictate, and later on Stop, which stands in its place.
    case talkPressed
    /// The finger moved this far towards the other end of the bar.
    case talkMoved(CGFloat)
    case talkReleased
    /// A tap on the empty bar or on the waveform, or the VoiceOver magic tap.
    case toggled
    case cancelTapped
    case keepAsSpokenTapped
    case sideTapped
    case noticeTapped
    case stepsClosed
    case modeTapped
    case modeChosen(String)
    case insertLastTapped
    /// A key is about to change the text. Sent before the text changes.
    case typed
    /// The text, the cursor or the field changed, whoever did it.
    case fieldChanged
}

/// What a hand feels.
enum BarFeel: Equatable, Sendable {
    case listening, stopped, inserted, cancelled, atCancelPoint, warning, resized
}
