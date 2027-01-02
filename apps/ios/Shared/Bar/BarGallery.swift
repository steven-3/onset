#if DEBUG
import OnsetText
import SwiftUI

/// Every state of the bar in both sizes, for looking at. Nothing here listens or types.
struct BarGallery: View {
    /// Launch with `-bar Listening` to begin with that state: a drag on a bar does not scroll.
    private let samples = UserDefaults.standard.string(forKey: "bar").map { first in
        Array(BarSample.all.drop { $0.name != first })
    } ?? BarSample.all

    @Environment(\.verticalSizeClass) private var height

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                ForEach(samples) { sample in
                    VStack(alignment: .leading, spacing: 6) {
                        Text(sample.name).font(.footnote.weight(.semibold)).padding(.leading, 12)
                        ForEach(KeyboardSize.allCases, id: \.self) { size in
                            SampleKeyboard(sample: sample, size: size, isLandscape: height == .compact)
                                .id(height == .compact)
                        }
                    }
                }
            }
            .padding(.vertical)
        }
        .background(Palette.canvas)
    }
}

/// One state with its keyboard around it. The keys are only drawn.
struct SampleKeyboard: View {
    private let model: BarModel
    private let shape: KeyboardShape

    init(sample: BarSample, size: KeyboardSize, isLandscape: Bool = false, textStep: Int = 0) {
        model = sample.model()
        shape = KeyboardShape(memory: KeyboardMemory(UserDefaults(suiteName: "bar-gallery")!))
        shape.change(to: size, isRemembered: false)
        shape.isLandscape = isLandscape
        shape.textStep = textStep
    }

    var body: some View {
        let isTall = model.state.isTall
        KeyboardFace(model: model, shape: shape)
            .overlay(alignment: .bottom) {
                if !model.isChoosingMode, model.state != .fullAccessSteps { keys }
            }
            .frame(height: shape.metrics.keyboardHeight(isTall: isTall))
            .background(Self.backdrop)
    }

    /// About what iOS draws behind a keyboard.
    private static let backdrop = Tokens.ColorPair(light: 0xD9DADF, dark: 0x202022).color

    private var keys: some View {
        let metrics = shape.metrics
        let rows = metrics.size == .compact ? [7, 3] : [10, 9, 9, 4]
        return VStack(spacing: metrics.isLandscape ? 8 : Tokens.Size.rowGap) {
            ForEach(Array((metrics.isLandscape && metrics.size == .compact ? [9] : rows).enumerated()), id: \.offset) { _, count in
                HStack(spacing: Tokens.Size.keyGap) {
                    ForEach(0..<count, id: \.self) { _ in
                        RoundedRectangle(cornerRadius: Tokens.Size.keyRadius).fill(Palette.key)
                    }
                }
            }
        }
        .padding(.horizontal, metrics.margin)
        .padding(.top, 8)
        .frame(height: metrics.keysHeight)
    }
}

struct BarSample: Identifiable {
    let name: String
    var state: BarState = .rest
    var mode = "clean"
    var suggestions: [String] = []
    var isChoosingMode = false
    var hasFullAccess = true
    var slide: CGFloat = 0
    var id: String { name }

    static let all: [BarSample] = [
        .init(name: "Rest"),
        .init(name: "Rest, long mode name", mode: "professional"),
        .init(name: "Suggestions", suggestions: ["=ent", "entrance", "entry"]),
        .init(name: "Suggestions, long mode name", mode: "professional", suggestions: ["=ent", "entrance", "entry"]),
        .init(name: "Opening", state: .opening(Talk())),
        .init(name: "Opening, slow", state: .opening(Talk(), isSlow: true)),
        .init(name: "Listening", state: .listening(Talk())),
        .init(name: "Holding", state: .listening(Talk(isHeld: true)), slide: 6),
        .init(name: "Words in the bar", state: .listening(Talk(wordsInBar: true))),
        .init(name: "Holding, words in the bar", state: .listening(Talk(isHeld: true, wordsInBar: true))),
        .init(name: "Finishing", state: .finishing()),
        .init(name: "Rewriting", state: .finishing(isSlow: true)),
        .init(name: "Inserted", state: .inserted()),
        .init(name: "Interrupted", state: .inserted(wasInterrupted: true)),
        .init(name: "Undoable", state: .undoable),
        .init(name: "Undoable, long mode name", state: .undoable, mode: "professional"),
        .init(name: "Cancelled", state: .cancelled()),
        .init(name: "Cancelled, later", state: .cancelled(showsMode: true)),
        .init(name: "Choosing a mode", isChoosingMode: true),
        .init(name: "Without Full Access", hasFullAccess: false),
        .init(name: "Full Access steps", state: .fullAccessSteps, hasFullAccess: false),
    ] + notices.map { .init(name: "Notice: \(BarCopy.text(for: $0).title). \(BarCopy.text(for: $0).line)", state: .notice($0)) } + [
        .init(name: "Notice: the app did not open", state: .notice(.cannotRecord, didNotOpen: true)),
    ]

    private static let notices: [Notice] = [
        .needsFullAccess, .microphoneNotAsked, .microphoneDenied, .microphoneBusy, .cannotRecord,
        .recognizerFailed, .nothingHeard, .languageMissing,
        .wordsSafe(afterClosing: false), .wordsSafe(afterClosing: true),
        .learned(LearnedName(term: Term(id: "1", term: "Kaitlyn", heardAs: ["Katelyn"]))),
    ]

    func model() -> BarModel {
        let session = SampleDictation(isMoving: state.isListening)
        let field = SampleField()
        let store = UserDefaults(suiteName: "bar-gallery")!
        let model = BarModel(.init(
            field: field, inPlace: { session }, clean: { heard, _ in heard }, rules: { heard, _ in heard },
            history: Dictations(folder: .temporaryDirectory.appending(path: "bar-gallery")),
            preferences: Preferences(store)))
        model.showSample(self, take: Take(session: session, field: field, allowsLive: false, history: nil))
        return model
    }
}

private extension BarModel {
    func showSample(_ sample: BarSample, take: Take) {
        self.take = take
        state = sample.state
        isChoosingMode = sample.isChoosingMode
        slide = sample.slide
        secondsSpoken = 7
        isTyping = !sample.suggestions.isEmpty
        suggestions = sample.suggestions.map {
            $0.hasPrefix("=") ? Suggestion(text: String($0.dropFirst()), isVerbatim: true) : Suggestion(text: $0)
        }
        if suggestions.count > 1 { suggestions[1].isNext = true }
        mode = sample.mode
        hasFullAccess = sample.hasFullAccess
        lastText = sample.isChoosingMode ? "Hey, are we still on for Saturday?" : nil
    }
}

private final class SampleField: HostField {
    var textBeforeCursor: String? { "" }
    var textAfterCursor: String? { nil }
    var selectedText: String? { nil }
    var fieldID: UUID? { nil }
    var takesLiveWords: Bool { true }
    var isPrivate: Bool { false }
    func insertText(_ text: String) {}
    func deleteBackward() {}
}

/// Made-up sound, so that the waveform can be looked at.
@Observable
private final class SampleDictation: Dictating {
    var phase = DictationSession.Phase.listening
    var words = HeardWords(open: "I’d like a check up for my left knee, it started after a run last")
    var levels: [Float]
    var seconds = 4.0
    var isActive: Bool { true }
    var onWords: ((String) -> Void)?
    var onFinish: ((DictationResult) -> Void)?
    private var sound: Task<Void, Never>?

    init(isMoving: Bool) {
        levels = (0..<64).map(Self.level)
        guard isMoving else { return }
        sound = Task { [weak self] in
            for index in 64... {
                try? await Task.sleep(for: .milliseconds(50))
                guard !Task.isCancelled, let self else { return }
                levels = levels.suffix(63) + [Self.level(index)]
                seconds += 0.05
            }
        }
    }
    private static func level(_ index: Int) -> Float {
        let x = Double(index)
        return sin(x / 8) < -0.75 ? 0.04 : Float(abs(sin(x * 0.9) * 0.5 + sin(x * 0.37) * 0.4) + 0.08)
    }
    func start(mode: String) {}
    func stop() { sound?.cancel() }
    func cancel() -> String { "" }
    func dismiss() {}
}

#Preview { BarGallery() }
#endif
