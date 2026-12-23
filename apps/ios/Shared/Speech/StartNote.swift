import Foundation

/// How one dictation in the keyboard began, step by step, so that a slow start explains itself.
/// No words, no app, and of a headset only that it was one.
nonisolated struct StartNote: Codable, Equatable, Sendable {
    /// Who listened.
    enum Way: String, Codable, Sendable { case keyboard, app }
    enum End: String, Codable, Sendable {
        case listening
        /// The user did not wait for it.
        case stopped
        case failed
    }

    var at = Date()
    var way = Way.keyboard
    var end = End.listening
    /// Seconds from the tap to the first sound, or to the end without one. All others count from the
    /// tap too.
    var total: Double
    /// Something had to end first: the dictation before, or an app that did not answer.
    var waited: Double?
    var page: WebMicrophone.Opening.Page?
    var pageReady: Double?
    var recognizer: Double?
    var microphone: Double?
    /// The way of the sound out of the page.
    var outlet: Double?
    var isOwnMicrophone: Bool?
    /// Since the dictation before: how often iOS said that memory is short, and ended the page.
    var warnings = 0
    var endings = 0
    /// How long the dictation before took to give the phone's sound back.
    var gaveBack: Double?

    /// Such as "0.3 s".
    var time: String { "\(Self.seconds(total)) s" }

    /// In one line, for whoever wants to know why.
    var steps: String {
        var steps: [String] = []
        func step(_ name: String, _ time: Double?) { if let time { steps.append("\(name) \(Self.seconds(time))") } }
        switch end {
        case .listening: break
        case .stopped: steps.append("stopped before it listened")
        case .failed: steps.append("failed")
        }
        if way == .app { steps.append("the Onset app listened") }
        if let waited, waited >= 0.05 { step("waited", waited) }
        switch page {
        case .ready: step("page was ready", pageReady)
        case .loading: step("page was loading", pageReady)
        case .missing: step("page loaded anew", pageReady)
        case nil: break
        }
        step("recognizer", recognizer)
        step("microphone", microphone)
        step("sound path", outlet)
        if let isOwnMicrophone { steps.append(isOwnMicrophone ? "iPhone microphone" : "headset microphone") }
        if warnings > 0 { steps.append("low memory \(warnings)×") }
        if endings > 0 { steps.append("iOS ended the page \(endings)×") }
        step("the one before gave the sound back in", gaveBack)
        return steps.joined(separator: ", ")
    }

    private static func seconds(_ time: Double) -> String {
        time.formatted(.number.precision(.fractionLength(time < 0.1 ? 2 : 1)).locale(Locale(identifier: "en_US")))
    }
}

/// The last starts, in the folder the app and the keyboard share. They stay on this iPhone.
nonisolated struct StartNotes: Sendable {
    static let kept = 20
    let folder: LinkFolder

    /// Newest first.
    var all: [StartNote] { folder.read([StartNote].self, from: .starts) ?? [] }

    func add(_ note: StartNote) {
        try? folder.write(Array(([note] + all).prefix(Self.kept)), to: .starts)
    }

    /// All of them as text, for the clipboard.
    static func text(_ notes: [StartNote], build: String) -> String {
        let time = Date.ISO8601FormatStyle(timeZone: .current).dateTimeSeparator(.space)
        return (["Onset \(build). Seconds after the tap."] + notes.map {
            "\($0.at.formatted(time)): \($0.time)" + ($0.steps.isEmpty ? "" : ", \($0.steps)")
        }).joined(separator: "\n")
    }
}
