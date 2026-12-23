import SwiftUI

// Only the camera housing is illustrative. The app uses AppKit's safe areas.
private let book = ScreenLayout(usable: CGRect(x: 0, y: 60, width: 1512, height: 884),
                                notch: CGRect(x: 656, y: 944, width: 200, height: 38))
private let display = ScreenLayout(usable: CGRect(x: 0, y: 60, width: 1920, height: 996), notch: nil)

/// The recording bar at one moment, on a picture.
struct BarPicture: NSViewRepresentable {
    static let voice: [Float] = [
        0.004, 0.01, 0.02, 0.01, 0.05, 0.09, 0.06, 0.1, 0.17, 0.11, 0.04, 0.06, 0.12, 0.24,
        0.16, 0.05, 0.08, 0.15, 0.07, 0.03, 0.04, 0.07, 0.03, 0.01, 0.02, 0.03, 0.01, 0.004
    ]
    let frame: PillView.Frame
    var levels = voice
    var clock = Readout.clock(7)

    init(_ state: PillState, words: String = "", levels: [Float] = voice, seconds: Int = 7) {
        clock = Readout.clock(seconds)
        frame = .settled(.init(state: state, words: words, clock: clock))
        self.levels = levels
    }
    init(frame: PillView.Frame) { self.frame = frame }

    func makeNSView(context: Context) -> PillView {
        PillView(frame.layers.last?.face.state ?? .noModel, levels: levels, clock: clock, initial: frame)
    }

    func updateNSView(_ view: PillView, context: Context) {}

    /// On the screen macOS draws the shadow of the panel. In a picture an AppKit view casts it upside down.
    var floating: some View {
        fixedSize().shadow(color: Color(nsColor: Ink.barShadow).opacity(DesignTokens.Bar.shadowAlpha),
                           radius: DesignTokens.Bar.shadowBlur / 2, y: -DesignTokens.Bar.shadowDrop)
    }
}

private struct ScreenTop: View {
    let bar: BarPicture
    var screen = book

    var body: some View {
        let place = screen.recordingFrame(avoiding: nil)
        let notch = screen.notch ?? CGRect(x: screen.usable.midX, y: screen.usable.maxY, width: 0, height: 24)
        ZStack(alignment: .top) {
            Onset.desktop
            Onset.canvas.padding(.top, notch.height)
            Color.black.frame(width: notch.width, height: notch.height)
                .clipShape(UnevenRoundedRectangle(bottomLeadingRadius: Radius.card, bottomTrailingRadius: Radius.card))
            bar.floating.offset(x: place.midX - screen.usable.midX, y: notch.maxY - place.maxY)
        }.frame(width: 624, height: 136)
    }
}

extension SnapshotRenderer {
    static func motion(to directory: URL) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        typealias Frame = PillView.Frame
        let listening = PillState.listening(.hold, "Prompt"), locked = PillState.listening(.handsFree, "Prompt")
        let clause = "Could you send the revised proposal to the design team"
        let sentence = clause + " before our meeting tomorrow morning?"
        let revision = "Could you send the revised schedule to the design team before our meeting tomorrow morning?"
        let long = revision + " We need time to review the estimates and confirm the dates with everyone."
        let states: [(String, BarPicture)] = [
            ("Listening", .init(listening)),
            ("Silence", .init(listening, levels: [], seconds: 0)),
            ("Long take", .init(.listening(.hold, "Professional"), seconds: 754)),
            ("Hands-free", .init(locked, seconds: 72)),
            ("Long mode name", .init(.listening(.handsFree, "Weekly product reviews and interviews"), seconds: 72)),
            ("Transcribing", .init(.working(CoreCopy.statusTranscribing))),
            ("Rewriting", .init(.working(CoreCopy.statusRewriting))),
            ("Inserted", .init(.inserted(.app("Notes")))),
            ("Clipboard", .init(.inserted(.clipboard))),
            ("Learned", .init(.learned(LearnedWord(entryId: "", term: "Kaitlyn", heard: "Katelyn", created: true)))),
            ("Error", .init(.error("Microphone disconnected. Select another device."))),
            ("Permission", .init(.permission(.microphone))),
            ("Model", .init(.noModel)),
            ("Not pasted", .init(.notPasted(.deliveryFailed))),
            ("Password field", .init(.notPasted(.secureField))),
            ("Typing blocked", .init(.notPasted(.secureField, blockedBy: "1Password"))),
            ("Hint", .init(.hint("Right ⌘", "Prompt"))),
            ("Words", .init(listening, words: "Could you send")),
            ("Two lines", .init(listening, words: sentence)),
            ("Overflow", .init(listening, words: long)),
            ("Hands-free words", .init(locked, words: sentence)),
            ("Words, rewriting", .init(.working(CoreCopy.statusRewriting), words: sentence)),
            ("Arabic", .init(listening, words: "هل نلتقي غدًا؟"))
        ]
        try write(to: directory, name: "states", size: CGSize(width: 1376, height: 136 * states.count), scheme: .light) {
            VStack(spacing: 0) {
                ForEach(states.indices, id: \.self) { index in
                    HStack(spacing: 0) {
                        Text(states[index].0).frame(width: 128)
                        ScreenTop(bar: states[index].1)
                        ScreenTop(bar: states[index].1, screen: display).environment(\.colorScheme, .dark)
                    }
                }
            }.font(Type.label).foregroundStyle(Onset.text).background(Onset.canvas)
        }
        // The frame of design/pictures/recording-bar.png.
        try write(to: directory, name: "approved", size: CGSize(width: 1200, height: 420), scheme: .dark) {
            ZStack {
                Onset.desktop
                ForEach([(states[0], 600.0, 130.0), (states[6], 476, 256), (states[7], 755, 256)], id: \.0.0) { state, x, y in
                    // The bar hangs from the top of its panel.
                    state.1.floating.position(x: x, y: y + (LayoutSize.strip.height - StripLayout.compact.height) / 2)
                }
            }
        }
        let listen = Frame.settled(.init(state: listening)), cancel = { () -> Frame in
            var face = PillView.Face(state: listening)
            face.hover = .cancel
            return .settled(face)
        }()
        let phrase = Frame.settled(.init(state: listening, words: "Could you send"))
        let wide = Frame.settled(.init(state: listening, words: clause))
        let full = Frame.settled(.init(state: listening, words: sentence))
        let working = Frame.settled(.init(state: .working(CoreCopy.statusRewriting)))
        let done = Frame.settled(.init(state: .inserted(.app("Notes"))))
        let learned = PillView.Face(state: .learned(LearnedWord(entryId: "", term: "Kaitlyn", heard: "Katelyn", created: true)))
        for (name, start, end) in [("opening", Frame.opening(.init(state: listening)), listen), ("cancel", listen, cancel),
                                   ("locking", listen, .settled(.init(state: locked))), ("words", listen, phrase),
                                   ("widen", phrase, wide), ("fill", wide, full),
                                   ("locking-words", full, .settled(.init(state: locked, words: sentence))),
                                   ("settling-words", full, .settled(.init(state: .working(CoreCopy.statusRewriting), words: sentence))),
                                   ("settling", listen, working), ("done", working, done), ("learned", .opening(learned), .settled(learned)), ("closing", done, done.closed())] {
            try write(to: directory, name: "motion-" + name, size: CGSize(width: 720, height: 816), scheme: .light) {
                VStack(spacing: 0) {
                    ForEach([0, 30, 60, 100, 145, 190], id: \.self) { ms in
                        HStack(spacing: 0) {
                            Text("\(ms) ms").monospacedDigit().frame(width: 96)
                            ScreenTop(bar: .init(frame: start.toward(end, fraction: CGFloat(ms) / (1000 * PillView.morph))))
                        }
                    }
                }.font(Type.label).foregroundStyle(Onset.text).background(Onset.canvas)
            }
        }
        let menu = MenuPopover(open: { _ in }, setup: {}, demo: {})
        let store = Store(MockEngineClient())
        let samples = [0, 30, 60, 100, 145, 180]
        try writePair(to: directory, name: "popover", size: CGSize(width: 1248, height: 1200)) {
            VStack(spacing: 0) {
                ForEach(0..<2) { row in
                    HStack(spacing: 0) {
                        ForEach(0..<3) { col in
                            let ms = samples[row * 3 + col]
                            let fraction = Motion.curve.value(at: Double(ms) / (1000 * PopoverMotion.enter))
                            let amount = PopoverMotion.first + (1 - PopoverMotion.first) * fraction
                            VStack(spacing: 0) {
                                Image(nsImage: Glyph.idle.image).frame(height: 39)
                                menu.scaleEffect(PopoverMotion.scale(amount), anchor: .top).opacity(amount)
                                Spacer(minLength: 0)
                            }.frame(width: 416, height: 600)
                                .overlay(alignment: .topLeading) {
                                    Text("\(ms) ms").font(Type.body).monospacedDigit().padding(Space.gap)
                                }
                        }
                    }
                }
            }.onset(store).background(Onset.desktop)
        }
    }
}
