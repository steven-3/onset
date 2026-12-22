// Stand-ins for parts other branches build. Delete this file once they are in.
import OnsetText
import SwiftUI

final class AppMicrophone: AudioSource {
    init() {}
    func start() async throws -> AsyncThrowingStream<Samples, any Error> { throw ListeningProblem.failed("stand-in") }
    func stop() async {}
}

final class AppleRecognizer: Recognizer {
    init() {}
    func start(language: Locale, hints: [String]) async throws -> AsyncThrowingStream<HeardWords, any Error> {
        AsyncThrowingStream { _ in }
    }
    func feed(_ samples: Samples) async {}
    func finish() async throws -> String { "" }
    func cancel() async {}
}

final class Cleaner {
    init() {}
    func clean(_ heard: String, mode: String) async -> String {
        TextEngine(vocabulary: [], smartFormatting: true, language: "en-US").clean(heard: heard, mode: mode).text
    }
}

enum SpeechLanguages {
    static func supported() async -> [Locale] { ["en-US", "en-GB", "de-DE"].map(Locale.init) }
    static func isInstalled(_ locale: Locale) async -> Bool { false }
    static func install(_ locale: Locale, progress: @escaping (Double) -> Void) async throws {
        for step in 0...20 {
            try await Task.sleep(for: .milliseconds(120))
            progress(Double(step) / 20)
        }
    }
}

struct SettingLabel {
    var id: String
    var label: String
    var help: String
}

func settingLabels() -> [SettingLabel] {
    [
        SettingLabel(id: "smart_formatting", label: "Smart formatting", help: "Writes spoken lists, numbers, quotes and spelled-out words the way you meant them."),
        SettingLabel(id: "history.enabled", label: "Save history", help: "Your history is stored on this iPhone."),
        SettingLabel(id: "history.retention_days", label: "Keep dictations for", help: "Your history is stored on this iPhone."),
        SettingLabel(id: "keyboard_opens_as", label: "Size when it opens", help: "Compact is the talk bar and a few keys. Full adds the letters."),
        SettingLabel(id: "live_words_in_field", label: "Words appear while you talk", help: "They show in the text field and are cleaned up when you stop. Off, they show in the bar."),
        SettingLabel(id: "key_clicks", label: "Key clicks", help: "A click for each key, if keyboard clicks are on in Settings."),
        SettingLabel(id: "haptics", label: "Haptics", help: "A tap in your hand when Onset starts listening and when your text is in."),
        SettingLabel(id: "swipe_to_type", label: "Swipe to type", help: "Slide from letter to letter to write a word."),
        SettingLabel(id: "stay_ready_minutes", label: "Stay ready after opening Onset", help: "While it is ready, iOS shows the orange dot. Nothing is recorded until you tap Dictate."),
        SettingLabel(id: "language", label: "Language", help: "The language you speak."),
        SettingLabel(id: "rewrite_with_apple_intelligence", label: "Rewrite with Apple Intelligence", help: "Improves Professional and Prompt. Your words stay on this iPhone."),
    ]
}

struct SharedWords {
    var rewriting = "Rewriting…"
    var copiedToClipboard = "Copied to clipboard"
    var notPasted = "Not pasted"
    var cancelled = "Cancelled"
    var historyOff = "History is off"
    var historyEmpty = "Your first dictation will appear here."
}

func words() -> SharedWords { SharedWords() }

struct WaveformView: View {
    var levels: [Float]
    var color: Color
    var body: some View {
        Canvas { context, size in
            for (index, level) in levels.reversed().enumerated() {
                let x = size.width - CGFloat(index) * 5 - 1.5
                guard x > 0 else { break }
                let height = 3 + (size.height - 3) * CGFloat(level)
                context.fill(
                    Path(roundedRect: CGRect(x: x - 1.5, y: (size.height - height) / 2, width: 3, height: height), cornerRadius: 1.5),
                    with: .color(color.opacity(min(1, x / 48))))
            }
        }
    }
}

struct MarkShape: Shape {
    var opening: CGFloat
    nonisolated func path(in rect: CGRect) -> Path {
        let scale = min(rect.width / 31, rect.height / 32)
        var path = Path()
        path.addLines([CGPoint(x: 0, y: 14), CGPoint(x: 8, y: 4), CGPoint(x: 8, y: 22)])
        path.closeSubpath()
        path.addLines([CGPoint(x: 12, y: 10), CGPoint(x: 19, y: 0), CGPoint(x: 19, y: 22), CGPoint(x: 12, y: 32)])
        path.closeSubpath()
        path.addLines([CGPoint(x: 23, y: 9), CGPoint(x: 31, y: 12), CGPoint(x: 31, y: 17), CGPoint(x: 23, y: 27)])
        path.closeSubpath()
        return path.applying(CGAffineTransform(scaleX: scale, y: scale).translatedBy(
            x: (rect.width / scale - 31) / 2 + rect.minX / scale, y: (rect.height / scale - 32) / 2 + rect.minY / scale))
    }
}
