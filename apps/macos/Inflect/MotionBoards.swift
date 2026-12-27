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

    init(_ state: PillState, words: String = "", levels: [Float] = voice) {
        frame = .settled(.init(state: state, words: words))
        self.levels = levels
    }
    init(frame: PillView.Frame) { self.frame = frame }

    /// The same moment around a notch.
    func around(_ notch: CGSize) -> BarPicture {
        guard let face = frame.layers.last?.face else { return self }
        var picture = BarPicture(frame: .settled(.init(state: face.state, words: face.words, notch: notch)))
        picture.levels = levels
        return picture
    }

    func makeNSView(context: Context) -> PillView {
        let face = frame.layers.last?.face
        return PillView(face?.state ?? .noModel, words: face?.words ?? "", levels: levels, initial: frame)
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
            if bar.frame.layers.last?.face.notch != nil {
                bar.fixedSize()
            } else {
                bar.floating.offset(x: place.midX - screen.usable.midX, y: notch.maxY - place.maxY)
            }
            if let buddy = bar.frame.layers.last?.face.state.buddy {
                HStack(spacing: Space.gap) {
                    Image(nsImage: buddy.image).renderingMode(.template)
                    Text("10:42").font(Type.control)
                }.foregroundStyle(Onset.text).frame(height: notch.height)
                    .frame(maxWidth: .infinity, alignment: .trailing).padding(.trailing, Space.row)
            }
        }.frame(width: 624, height: bar.frame.layers.last?.face.scene == .buddy ? 244 : 136)
    }
}

extension SnapshotRenderer {
    static func conversation(to directory: URL, question: String, answer: String) throws {
        let sample = HelperSample()
        sample.say(question)
        guard let thinking = sample.view().alert else { throw CocoaError(.fileReadCorruptFile) }
        sample.say(question, { .answered(id: $0, answer: answer) })
        guard let reply = sample.view().alert else { throw CocoaError(.fileReadCorruptFile) }
        sample.say(question, { .notAnswered(id: $0, why: .tooSlow) })
        let thread = HelperSample()
        thread.news("waiting")
        guard let failed = sample.view().alert, let waiting = thread.view().alert else { throw CocoaError(.fileReadCorruptFile) }

        func part(_ count: Int) -> BarPicture {
            var partial = reply
            partial.line = answer.split(separator: " ").prefix(count).joined(separator: " ")
            partial.button = ""
            partial.step = .nothing
            return BarPicture(.alert(partial))
        }
        let stages: [(String, BarPicture)] = [
            ("01-listening", BarPicture(.talking, levels: [])),
            ("02-speaking", BarPicture(.talking, words: "How far", levels: [0.16])),
            ("03-question", BarPicture(.talking, words: question, levels: [0.06])),
            ("04-thinking", BarPicture(.alert(thinking), words: question)),
            ("05-answering", part(7)), ("06-answering", part(17)),
            ("07-answer", BarPicture(.alert(reply))),
            ("08-failed", BarPicture(.alert(failed))), ("09-waiting", BarPicture(.alert(waiting)))
        ]
        for (name, bar) in stages {
            for screen in [display, book] {
                let notch = screen.notch?.size
                let picture = notch.map { bar.around($0) } ?? bar
                try writePair(to: directory, name: name + (notch == nil ? "" : "-notch"), size: CGSize(width: 624, height: 244)) {
                    ScreenTop(bar: picture, screen: screen)
                }
            }
        }
        try writePair(to: directory, name: "menu", size: CGSize(width: 320, height: 48)) {
            HStack(spacing: Space.row) {
                ForEach(Buddy.allCases, id: \.self) { buddy in
                    Image(nsImage: buddy.image).renderingMode(.template)
                }
            }.foregroundStyle(Onset.text).frame(maxWidth: .infinity, maxHeight: .infinity).background(Onset.desktop)
        }
    }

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
            ("Silence", .init(listening, levels: [])),
            ("Hands-free", .init(locked)),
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
            ("Hint", .init(.hint("Right ⌘", "Prompt", .hold))),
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
                        ScreenTop(bar: states[index].1.around(book.notch!.size))
                        ScreenTop(bar: states[index].1, screen: display).environment(\.colorScheme, .dark)
                    }
                }
            }.font(Type.label).foregroundStyle(Onset.text).background(Onset.canvas)
        }
        // The frame of design/pictures/recording-bar.png.
        try write(to: directory, name: "approved", size: CGSize(width: 1200, height: 420), scheme: .dark) {
            ZStack {
                Onset.desktop
                ForEach([(states[0], 600.0, 130.0), (states[4], 476, 256), (states[5], 755, 256)], id: \.0.0) { state, x, y in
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
        func around(_ state: PillState, _ words: String = "") -> PillView.Face { .init(state: state, words: words, notch: book.notch!.size) }
        for (name, start, end) in [("opening", Frame.opening(around(listening)), Frame.settled(around(listening))),
                                   ("words", .settled(around(listening)), .settled(around(listening, "Could you send"))),
                                   ("fill", .settled(around(listening, "Could you send")), .settled(around(listening, sentence))),
                                   ("done", .settled(around(.working(CoreCopy.statusRewriting), sentence)), .settled(around(.inserted(.app("Notes"))))),
                                   ("closing", .settled(around(.inserted(.app("Notes")))), Frame.settled(around(.inserted(.app("Notes")))).closed())] {
            try write(to: directory, name: "motion-notch-" + name, size: CGSize(width: 720, height: 816), scheme: .light) {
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
