import InflectCore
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

        try buddyBoards(to: directory, question: question, thinking: thinking, reply: reply, waiting: waiting, failed: failed)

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
            ("05-answering", part(5)), ("06-answering", part(13)),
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

    /// All pictures use the bar's own drawing and alerts from the sample desk.
    private static func buddyBoards(to directory: URL, question: String, thinking: HelperAlert, reply: HelperAlert,
                                    waiting: HelperAlert, failed: HelperAlert) throws {
        typealias Sample = AgendaSample
        func show(_ sample: HelperSample) throws -> BarPicture {
            guard let alert = sample.view().alert, let badge = PillState.alert(alert).badge,
                  NSImage(systemSymbolName: badge.symbol, accessibilityDescription: nil) != nil else {
                throw CocoaError(.fileReadCorruptFile)
            }
            return BarPicture(.alert(alert))
        }
        func say(_ words: String, _ done: FfiTalkDone? = nil) throws -> BarPicture {
            let sample = HelperSample()
            sample.agenda("9:00", AgendaItems(events: [
                Sample.event(0, "10:30", "Design review"), Sample.event(0, "13:15", "Lunch with Ada"),
                Sample.event(0, "16:00", "Studio visit")
            ]))
            sample.say(words, done.map { result in { _ in result } })
            return try show(sample)
        }
        func upcoming(_ clock: String, _ items: AgendaItems, _ mark: HelperMark) throws -> BarPicture {
            let sample = HelperSample(nil)
            sample.agenda(clock, items)
            guard sample.view().alert?.mark == mark else { throw CocoaError(.fileReadCorruptFile) }
            return try show(sample)
        }
        func news(_ state: String, _ index: Int) throws -> BarPicture {
            let sample = HelperSample()
            sample.news(state, index)
            return try show(sample)
        }
        let listening = BarPicture(.talking, words: question, levels: [0.12])
        let thinking = BarPicture(.alert(thinking), words: question)
        let answer = BarPicture(.alert(reply))
        let examples: [(name: String, label: String, bar: BarPicture)] = [
            ("listening", "Listening", listening), ("thinking", "Thinking", thinking), ("answer", "Answer", answer),
            ("meeting", "Calendar event", try upcoming("9:50", AgendaItems(events: [Sample.event(0, "10:00", "Design review", call: true)]), .event)),
            ("flight", "Flight", try upcoming("10:10", AgendaItems(events: [Sample.event(0, "14:10", "Flight to Lisbon")]), .flight)),
            ("evening", "Early start tomorrow", try upcoming("21:00", AgendaItems(events: [Sample.event(1, "7:10", "Flight to Lisbon")]), .evening)),
            ("due", "Reminder due", try upcoming("14:00", AgendaItems(reminders: [Sample.reminder("14:00", "Water the plants")]), .reminder)),
            ("added", "Reminder added", try say("Remind me at 5 to call the bank", .reminded(id: "made"))),
            ("schedule", "What’s next?", try say("What’s next?")),
            ("waiting", "T3 Code is waiting", BarPicture(.alert(waiting))),
            ("finished", "T3 Code finished", try news("finished", 2)),
            ("thread-failed", "T3 Code failed", try news("failed", 1)),
            ("screenshot", "Screenshot saved", try say("Take a screenshot", .shotSaved(path: "/made-up.png"))),
            ("hint", "Missing a detail", try say("Remind me")),
            ("timeout", "Answer timed out", BarPicture(.alert(failed)))
        ]
        let cases = directory.appending(path: "use-cases", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: cases, withIntermediateDirectories: true)
        for example in examples {
            for screen in [display, book] {
                let notch = screen.notch?.size
                let picture = notch.map { example.bar.around($0) } ?? example.bar
                try writePair(to: cases, name: example.name + (notch == nil ? "" : "-notch"), size: CGSize(width: 624, height: 244)) {
                    ScreenTop(bar: picture, screen: screen)
                }
            }
        }
        try writePair(to: directory, name: "overview", size: CGSize(width: 1404, height: 1032)) {
            ZStack {
                Onset.desktop
                VStack(alignment: .leading, spacing: Space.group) {
                    Text("Onset on your Mac").font(Type.page)
                    Grid(alignment: .topLeading, horizontalSpacing: Space.group, verticalSpacing: Space.section) {
                        ForEach(0..<5, id: \.self) { row in
                            GridRow {
                                ForEach(0..<3, id: \.self) { column in
                                    let example = examples[row * 3 + column]
                                    VStack(alignment: .leading, spacing: Space.gap) {
                                        Text(example.label).font(Type.label.weight(.medium))
                                        example.bar.floating.frame(width: AlertLayout.width)
                                    }
                                }
                            }
                        }
                    }
                }.foregroundStyle(Onset.text)
            }
        }
        let dictation = [
            BarPicture(.listening(.hold, "Clean"), words: question),
            BarPicture(.working(CoreCopy.statusTranscribing), words: question),
            BarPicture(.inserted(.app("Notes")))
        ]
        let talking = [listening, thinking, answer]
        for (name, notch) in [("flow", nil), ("flow-notch", book.notch?.size)] {
            try writePair(to: directory, name: name, size: CGSize(width: 1176, height: 592)) {
                ZStack {
                    Onset.desktop
                    Grid(horizontalSpacing: Space.group, verticalSpacing: Space.section) {
                        GridRow {
                            Text("Dictation")
                            Text(CoreCopy.talkToOnset)
                        }.font(Type.section)
                        ForEach(0..<3, id: \.self) { index in
                            GridRow {
                                ForEach(0..<2, id: \.self) { side in
                                    let bar = side == 0 ? dictation[index] : talking[index]
                                    if let notch { bar.around(notch).fixedSize() } else { bar.floating }
                                }
                            }
                        }
                    }.foregroundStyle(Onset.text)
                }
            }
        }
        try write(to: directory, name: "alternatives-dark", size: CGSize(width: 864, height: 340), scheme: .dark) {
            ZStack {
                Onset.desktop
                VStack(spacing: Space.group) {
                    Text("Two faces for Onset").font(Type.page)
                    HStack(spacing: Space.group) {
                        ForEach(["Visor", "Eyes only"], id: \.self) { name in
                            VStack(spacing: Space.row) {
                                Text(name).font(Type.label.weight(.medium))
                                HStack(spacing: Space.group) {
                                    ForEach([Buddy.idle, .listening, .thinking, .done], id: \.self) { pose in
                                        Canvas { context, size in
                                            context.withCGContext { cg in
                                                cg.translateBy(x: size.width / 2, y: size.height / 2)
                                                cg.scaleBy(x: 1, y: -1)
                                                if name == "Eyes only" {
                                                    cg.clip(to: CGRect(x: -size.width * 0.22, y: -size.height * 0.16,
                                                                       width: size.width * 0.44, height: size.height * 0.30))
                                                }
                                                pose.draw(at: .zero, width: size.width, ink: Ink.barText, voice: 0.8, in: cg)
                                            }
                                        }.frame(width: Buddy.width, height: Buddy.width)
                                    }
                                }.padding(Space.section).background(Onset.canvas, in: .rect(cornerRadius: Radius.card))
                            }
                        }
                    }
                    Text("The visor keeps Onset recognizable at menu bar size, even when the eyes change.").font(Type.entry)
                }.foregroundStyle(Onset.text)
            }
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
