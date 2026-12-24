import CoreMotion
import SwiftUI

/// For testing: how strong the keys feel, what Apple’s keyboard is made of, and both keyboards measured
/// on a table. Only the strength stays when the page is left.
struct CompareKeyboards: View {
    @Environment(AppModel.self) private var model
    @State private var apple: Result<String, any Error>?
    @State private var text = ""
    @State private var recorder = KeyRecorder()
    @FocusState private var isTyping: Bool

    var body: some View {
        CardList {
            Section {
                LabeledContent("Strength", value: model.settings.tapStrength, format: .number.precision(.fractionLength(2)))
                    .monospacedDigit()
                Slider(value: Bindable(model.settings).tapStrength, in: KeyFeel.strengths, step: 0.02) { Text("Strength") }
                LabeledContent("Click volume", value: model.settings.clickLevel, format: .number)
                    .monospacedDigit()
                Slider(
                    value: Bindable(model.settings).clickLevel,
                    in: Double(KeyFeel.clickLevels.lowerBound)...Double(KeyFeel.clickLevels.upperBound), step: 1
                ) { Text("Click volume") }
                TextField("Type here", text: $text)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .focused($isTyping)
                if model.settings.tapStrength != KeyFeel.strength || Int(model.settings.clickLevel) != KeyFeel.clickLevel {
                    Button("Back to the standard") {
                        model.settings.tapStrength = KeyFeel.strength
                        model.settings.clickLevel = Double(KeyFeel.clickLevel)
                    }
                }
            } header: {
                CardTitle("How the keys feel and sound")
            } footer: {
                Footnote("Type here with both keyboards and move the sliders until they are the same. Onset keeps them.")
            }
            Section {
                switch apple {
                case .success(let numbers): report(numbers)
                case .failure(let problem): Text("Onset can not read them here. \(problem.localizedDescription)")
                case nil: ProgressView()
                }
            } header: {
                CardTitle("Apple’s numbers")
            } footer: {
                Footnote("For testing. Nothing on this page is stored or sent.")
            }
            Section {
                ForEach(KeyRecorder.Keyboard.allCases, id: \.self) { keyboard in
                    Button(recorder.running == keyboard ? "Stop" : "Measure \(keyboard.rawValue)") { toggle(keyboard) }
                        .disabled(recorder.running != nil && recorder.running != keyboard)
                }
                if recorder.running != nil {
                    Text(KeyMeasure.Kind.allCases.map { "\($0.rawValue) \(recorder.count($0))" }.joined(separator: "  "))
                        .monospacedDigit()
                }
                if let problem = recorder.problem { Text(problem) }
                if !recorder.results.isEmpty { report(recorder.report + "\n\nStrength \(model.settings.tapStrength), click volume \(Int(model.settings.clickLevel)), \(Self.phone)") }
            } header: {
                CardTitle("Measure")
            } footer: {
                Footnote("Lay the iPhone on a table in a quiet room, with its sound on. Choose a keyboard with the globe, then type 10 letters, 10 spaces and 10 deletes in the field above, one a second. Do the same with the other keyboard. The microphone and the motion sensor are on until it is done.")
            }
        }
        .tint(Palette.link)
        .navigationTitle("Compare with Apple’s keyboard")
        .navigationBarTitleDisplayMode(.inline)
        .task { apple = await Task.detached { AppleKeys.read() }.value }
        .onChange(of: text) { recorder.typed(from: $0, to: $1) }
        .onDisappear { recorder.stop() }
    }

    private func report(_ numbers: String) -> some View {
        VStack(alignment: .leading, spacing: Tokens.Space.small) {
            Text(numbers).font(.help).foregroundStyle(Palette.text).textSelection(.enabled)
            CopyTextButton(text: numbers)
        }
    }

    private func toggle(_ keyboard: KeyRecorder.Keyboard) {
        guard recorder.running == nil else { return recorder.stop() }
        text = ""
        isTyping = true
        recorder.start(keyboard, sound: model.soundForMeasuring())
    }

    private static var phone: String {
        var info = utsname()
        uname(&info)
        let name = withUnsafeBytes(of: info.machine) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
        return "\(name), iOS \(UIDevice.current.systemVersion)"
    }
}

/// Listens and feels while a keyboard is typed on. Keeps nothing but the numbers.
@Observable
final class KeyRecorder {
    enum Keyboard: String, CaseIterable { case apple = "Apple’s keyboard", onset = "Onset’s keyboard" }

    private(set) var running: Keyboard?
    private(set) var results: [Keyboard: [KeyMeasure.Kind: KeyMeasure.Numbers]] = [:]
    private(set) var problem: String?
    private var measure = KeyMeasure()
    @ObservationIgnored private let motion = CMMotionManager()
    @ObservationIgnored private var listening: Task<Void, Never>?

    var report: String {
        KeyMeasure.report(Keyboard.allCases.compactMap { keyboard in results[keyboard].map { (keyboard.rawValue, $0) } })
    }

    func count(_ kind: KeyMeasure.Kind) -> Int { measure.count(kind) }

    /// `sound` is the app’s one microphone, or nothing while somebody dictates.
    func start(_ keyboard: Keyboard, sound: (any AudioSource)?) {
        guard let sound else {
            problem = "Finish the dictation first."
            return
        }
        (running, problem, measure) = (keyboard, nil, KeyMeasure())
        motion.accelerometerUpdateInterval = 0.01
        motion.startAccelerometerUpdates(to: .main) { [weak self] shake, _ in
            guard let shake else { return }
            let (time, force) = (shake.timestamp, SIMD3(shake.acceleration.x, shake.acceleration.y, shake.acceleration.z))
            MainActor.assumeIsolated { self?.measure.shakes.append((time, force)) }
        }
        listening = Task { [weak self] in
            do {
                for try await samples in try await sound.start() {
                    guard !Task.isCancelled, let self else { break }
                    if measure.soundBegan == nil {
                        measure.soundBegan = Self.now - Double(samples.count) / KeyMeasure.rate
                    }
                    measure.sound += samples
                    // The sound of the last key needs a moment to arrive.
                    if measure.isDone, let last = measure.keys.last, Self.now - last.time > 0.6 { break }
                }
            } catch {
                self?.problem = error.localizedDescription
            }
            await sound.stop()
            self?.finish()
        }
    }

    /// The stream may be waiting for sound, which comes twenty times a second.
    func stop() { listening?.cancel() }

    func typed(from old: String, to new: String) {
        guard running != nil, old != new, !new.isEmpty || old.count == 1 else { return }
        measure.keys.append((Self.now, KeyMeasure.Kind(from: old, to: new)))
    }

    private func finish() {
        motion.stopAccelerometerUpdates()
        guard let keyboard = running else { return }
        let numbers = measure.numbers()
        if numbers.isEmpty { problem = problem ?? "Nothing was typed." } else { results[keyboard] = numbers }
        (running, measure, listening) = (nil, KeyMeasure(), nil)
    }

    private static var now: Double { ProcessInfo.processInfo.systemUptime }
}
