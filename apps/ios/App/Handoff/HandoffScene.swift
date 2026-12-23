import Foundation

/// What the handoff screen says at each moment.
struct HandoffScene: Equatable {
    enum Control: Equatable { case bar, none, copy, dictate, openSettings }

    var title: String
    var line: String
    var control: Control
    /// Going back is the next step, so the cue shows.
    var leadsBack = false

    init(phase: DictationSession.Phase, outcome: Listener.Outcome?) {
        switch phase {
        case .starting:
            self.init(OutsideWords.starting, OutsideWords.handoffStartingLine, .bar)
        case .listening:
            self.init(OutsideWords.handoffListening, OutsideWords.handoffListeningLine, .bar, leadsBack: true)
        case .finishing:
            self.init(said.rewriting, "", .none)
        case .failed(let problem):
            self.init(problem)
        case .idle:
            if let outcome, !outcome.result.text.isEmpty {
                let line = outcome.purpose.isPrivate ? OutsideWords.handoffPrivateLine : OutsideWords.handoffReadyLine
                self.init(OutsideWords.handoffReady, line, .copy, leadsBack: true)
            } else {
                self.init(OutsideWords.nothingHeard, OutsideWords.checkMicrophone, .dictate)
            }
        }
    }

    private init(_ problem: ListeningProblem) {
        switch problem {
        case .microphoneDenied:
            self.init(OutsideWords.microphoneOff, OutsideWords.microphoneOffLine, .openSettings)
        case .interrupted:
            self.init(OutsideWords.interrupted, OutsideWords.interruptedLine, .dictate)
        case .silent:
            self.init(OutsideWords.nothingHeard, OutsideWords.checkMicrophone, .dictate)
        case .languageUnavailable, .speechUnavailable:
            self.init(OutsideWords.noLanguage, OutsideWords.noLanguageLine, .none)
        case .fullAccessNeeded, .needsApp:
            self.init(OutsideWords.couldNotListen, "", .dictate)
        case .failed(let message):
            self.init(OutsideWords.couldNotListen, message, .dictate)
        }
    }

    private init(_ title: String, _ line: String, _ control: Control, leadsBack: Bool = false) {
        (self.title, self.line, self.control, self.leadsBack) = (title, line, control, leadsBack)
    }
}
