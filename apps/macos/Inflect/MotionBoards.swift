import InflectCore
import SwiftUI

// Only the camera housing is illustrative. The app uses AppKit's safe areas.
let book = ScreenLayout(usable: CGRect(x: 0, y: 60, width: 1512, height: 884),
                                notch: CGRect(x: 656, y: 944, width: 200, height: 38))
let display = ScreenLayout(usable: CGRect(x: 0, y: 60, width: 1920, height: 996), notch: nil)

/// The recording bar at one moment, on a picture.
struct BarPicture: NSViewRepresentable {
    static let voice: [Float] = [
        0.004, 0.01, 0.02, 0.01, 0.05, 0.09, 0.06, 0.1, 0.17, 0.11, 0.04, 0.06, 0.12, 0.24,
        0.16, 0.05, 0.08, 0.15, 0.07, 0.03, 0.04, 0.07, 0.03, 0.01, 0.02, 0.03, 0.01, 0.004
    ]
    let frame: PillView.Frame
    var levels = voice
    #if BEHAVIOR || WALKTHROUGH
    var moment: (turn: Buddy.Turn, time: Double)?
    var life = Buddy.Life()
    #endif

    /// What Buddy hears in a live chat.
    var heard = ""

    init(_ state: PillState, words: String = "", levels: [Float] = voice, threads: ThreadExtras? = nil, chat: Bool = false) {
        frame = .settled(.init(state: state, words: words, threads: threads, chat: chat))
        self.levels = levels
    }
    init(frame: PillView.Frame) { self.frame = frame }

    /// The same moment around a notch.
    func around(_ notch: CGSize) -> BarPicture {
        guard let face = frame.layers.last?.face else { return self }
        var picture = BarPicture(frame: .settled(.init(state: face.state, words: face.words, notch: notch, threads: face.threads, chat: face.chat)))
        picture.levels = levels
        picture.heard = heard
        return picture
    }

    func makeNSView(context: Context) -> PillView {
        let face = frame.layers.last?.face
        let view = PillView(face?.state ?? .noModel, words: face?.words ?? "", levels: levels, initial: frame)
        view.heard = heard
        #if BEHAVIOR || WALKTHROUGH
        if let moment { view.picture(moment.turn, at: moment.time, life: life) }
        #endif
        return view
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
    var height: CGFloat?

    var body: some View {
        let place = screen.recordingFrame(avoiding: nil)
        let notch = screen.notch ?? CGRect(x: screen.usable.midX, y: screen.usable.maxY, width: 0, height: 24)
        ZStack(alignment: .top) {
            Onset.desktop
            Onset.canvas.padding(.top, notch.height)
            Color.black.frame(width: notch.width, height: notch.height)
                .clipShape(UnevenRoundedRectangle(bottomLeadingRadius: Radius.card, bottomTrailingRadius: Radius.card))
            if bar.frame.layers.last?.face.notch != nil || bar.frame.layers.last?.face.scene == .buddy {
                bar.fixedSize()
            } else {
                bar.floating.offset(x: place.midX - screen.usable.midX, y: notch.maxY - place.maxY)
            }
            if let buddy = bar.frame.layers.last?.face.state.buddy {
                HStack(spacing: Space.tight) {
                    Image(nsImage: buddy.image).renderingMode(.template)
                    Text("10:42").font(Type.control)
                }.foregroundStyle(Onset.text).frame(height: notch.height)
                    .frame(maxWidth: .infinity, alignment: .trailing).padding(.trailing, Space.small)
            }
        }.frame(width: 624, height: height ?? (bar.frame.layers.last?.face.scene == .buddy ? 244 : 136))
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
        #if BEHAVIOR || WALKTHROUGH
        if CommandLine.arguments.contains("--buddy") {
            return try buddyMotion(to: directory, question: question, thinking: thinking, reply: reply)
        }
        #endif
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
        let listening = BarPicture(.talking, words: question, levels: Array(BarPicture.voice[9...13]))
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
            ("timeout", "Answer timed out", BarPicture(.alert(failed))),
            ("update", "Update ready", BarPicture(.update("1.2.3")))
        ]
        let chat = HelperSample()
        chat.desk.chatStarted(shortcut: HelperChoice().talkShortcut.display)
        let first = try show(chat).frame.layers[0].face.state
        var speaking = BarPicture(first, levels: Array(BarPicture.voice[9...13]), chat: true)
        speaking.heard = "How far is"
        var following = BarPicture(answer.frame.layers[0].face.state, levels: Array(BarPicture.voice[9...13]), chat: true)
        following.heard = "And how long would a passenger jet need for the whole trip to the"
        let chats: [(name: String, bar: BarPicture)] = [
            ("chat-open", BarPicture(first, levels: [], chat: true)), ("chat-speaking", speaking),
            ("chat-thinking", BarPicture(thinking.frame.layers[0].face.state, words: question, levels: [], chat: true)), ("chat-following", following)
        ]
        let cases = directory.appending(path: "use-cases", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: cases, withIntermediateDirectories: true)
        for example in examples.map({ (name: $0.name, bar: $0.bar) }) + chats {
            for screen in [display, book] {
                let notch = screen.notch?.size
                let picture = notch.map { example.bar.around($0) } ?? example.bar
                try writePair(to: cases, name: example.name + (notch == nil ? "" : "-notch"), size: CGSize(width: 624, height: 244)) {
                    ScreenTop(bar: picture, screen: screen)
                }
            }
        }
        #if BEHAVIOR || WALKTHROUGH
        if CommandLine.arguments.contains("--buddy") {
            for screen in [book, display] {
                let notch = screen.notch?.size
                let name = notch == nil ? "use-cases-no-notch" : "use-cases"
                try write(to: directory, name: name, size: CGSize(width: 2176, height: 1056), scheme: .dark) {
                    VStack(spacing: Space.section) {
                        ForEach(0..<4, id: \.self) { row in
                            HStack(spacing: Space.section) {
                                ForEach(0..<4, id: \.self) { column in
                                    let example = examples[row * 4 + column]
                                    let picture = notch.map { example.bar.around($0) } ?? example.bar
                                    VStack(alignment: .leading, spacing: Space.gap) {
                                        Text(example.label).font(Type.intro.weight(.medium))
                                        picture.fixedSize().frame(width: 508, height: 200, alignment: .top)
                                            .background(Onset.canvas.padding(.top, notch?.height ?? 24))
                                            .background(Onset.inset)
                                    }
                                }
                            }
                        }
                    }.foregroundStyle(Onset.text).frame(maxWidth: .infinity, maxHeight: .infinity).background(Onset.desktop)
                }
            }
            return
        }
        #endif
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
    }

    static func motion(to directory: URL) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        #if BEHAVIOR || WALKTHROUGH
        if CommandLine.arguments.contains("--show") { return try showBoards(to: directory) }
        if CommandLine.arguments.contains("--daily") { return try dailyBoards(to: directory) }
        if CommandLine.arguments.contains("--buddy") {
            return try conversation(to: directory, question: "How far is the Moon?",
                                    answer: "About 384,400 km away on average. Light takes 1.3 seconds to travel that far.")
        }
        #endif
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

#if BEHAVIOR || WALKTHROUGH
extension SnapshotRenderer {
    /// A question that is looked up, and answers with the pages they cite.
    private static func sourceBoard(to directory: URL) throws {
        let question = "Does the ferry to Lisbon run in a storm?"
        func searching() -> BarPicture {
            let sample = HelperSample()
            sample.say(question)
            _ = sample.desk.talkPart(id: 1, text: "")
            return BarPicture(.alert(sample.view().alert!), words: question)
        }
        func answered(_ answer: String, _ sources: [String]) -> BarPicture {
            let sample = HelperSample()
            sample.say(question) { .answered(id: $0, answer: answer, sources: sources) }
            let alert = sample.view().alert!
            return BarPicture(.alert(alert), threads: ThreadExtras(sample.desk.threads(now: sample.now), beside: alert))
        }
        let short = "Yes, from about 15:00, with 8 mm by the evening ([weather.example](https://weather.example/lisbon?utm_source=openai))."
        let long = "Yes. Showers start at about 15:00 and bring 8 mm by the evening, with gusts up to 60 km/h from the west. The morning stays dry at 17 °C, so go out before lunch and take a jacket for later."
        let bars = [searching(), answered(short, ["https://weather.example/lisbon"]),
                    answered(long, ["https://www.weather.example/lisbon", "https://news.example.org/rain", "https://forecast.for-the-whole-atlantic-coast.example.net/today"])]
        try write(to: directory, name: "sources", size: CGSize(width: 1320, height: 900), scheme: .dark) {
            Grid(horizontalSpacing: Space.section, verticalSpacing: Space.section) {
                ForEach(bars.indices, id: \.self) { row in
                    GridRow {
                        ForEach([true, false], id: \.self) { notched in
                            ScreenTop(bar: notched ? bars[row].around(book.notch!.size) : bars[row], screen: notched ? book : display, height: 272)
                        }
                    }
                }
            }.frame(maxWidth: .infinity, maxHeight: .infinity).background(Onset.desktop)
        }
    }

    /// --render-motion <folder> --buddy writes the native views at 30 frames a second.
    private static func buddyMotion(to directory: URL, question: String, thinking: HelperAlert, reply: HelperAlert) throws {
        let poses = Buddy.allCases
        let names = ["Resting", "Listening", "Thinking", "Answering", "Needs you", "Reminder", "Done", "Failed", "Sleeping"]
        func portrait(_ shape: Buddy.Shape, size: CGFloat) -> some View {
            Canvas { context, area in
                context.withCGContext { cg in
                    cg.translateBy(x: area.width / 2, y: area.height / 2)
                    cg.scaleBy(x: 1, y: -1)
                    shape.draw(at: .zero, width: size, in: cg)
                }
            }.frame(width: size, height: size)
        }
        try write(to: directory, name: "character", size: CGSize(width: 1024, height: 960), scheme: .dark) {
            VStack(spacing: 48) {
                ForEach(0..<3, id: \.self) { row in
                    HStack(spacing: 60) {
                        ForEach(0..<3, id: \.self) { column in
                            let index = row * 3 + column
                            let pose = poses[index]
                            VStack(spacing: 28) {
                                portrait(pose.shape(phase: 0.17, voice: 0.76), size: 164)
                                HStack(spacing: 10) {
                                    Image(nsImage: pose.image).renderingMode(.template)
                                    Text(names[index]).font(Type.section)
                                }
                            }.frame(width: 236)
                        }
                    }
                }
            }.foregroundStyle(Onset.text).frame(maxWidth: .infinity, maxHeight: .infinity).background(Color.black)
        }
        let voice = Array(BarPicture.voice[9...13])
        let comparison = [BarPicture(.listening(.hold, "Clean"), levels: voice), BarPicture(.talking, levels: voice)]
        try write(to: directory, name: "dictation-vs-talk", size: CGSize(width: 1320, height: 416), scheme: .dark) {
            Grid(horizontalSpacing: Space.section, verticalSpacing: Space.row) {
                GridRow {
                    Text("Dictation")
                    Text(CoreCopy.talkToOnset)
                }.font(Type.section)
                ForEach([true, false], id: \.self) { notched in
                    GridRow {
                        ForEach(0..<2, id: \.self) { i in
                            let bar = notched ? comparison[i].around(book.notch!.size) : comparison[i]
                            ScreenTop(bar: bar, screen: notched ? book : display, height: 156)
                        }
                    }
                }
            }.foregroundStyle(Onset.text).frame(maxWidth: .infinity, maxHeight: .infinity).background(Onset.desktop)
        }
        let sample = HelperSample()
        sample.news("finished", 2)
        let failure = HelperSample(), question2 = HelperSample()
        failure.news("failed", 1)
        question2.news("waiting", 0)
        var poked = Buddy.Life()
        poked.poke(at: 7.5)
        let acts: [(name: String, alert: HelperAlert, from: Double, life: Buddy.Life)] = [
            ("Finished", sample.view().alert!, 0, Buddy.Life()), ("Needs you", question2.view().alert!, 0, Buddy.Life()),
            ("Failed", failure.view().alert!, 0, Buddy.Life()), ("Poked", sample.view().alert!, 7.5, poked)
        ]
        try write(to: directory, name: "acts", size: CGSize(width: 2080, height: 900), scheme: .dark) {
            VStack(spacing: Space.section) {
                ForEach(0..<4, id: \.self) { row in
                    HStack(spacing: Space.gap) {
                        ForEach(0..<4, id: \.self) { column in
                            let act = acts[row], age = act.from + [0.06, 0.24, 0.5, 0.85][column]
                            var bar = BarPicture(.alert(act.alert))
                            let _ = bar.moment = (Buddy.Turn(from: Buddy.idle.shape(), to: PillState.alert(act.alert).buddy!, start: 0), age)
                            let _ = bar.life = act.life
                            bar.fixedSize().frame(width: 500, height: 190, alignment: .top)
                        }
                    }
                }
            }.frame(maxWidth: .infinity, maxHeight: .infinity).background(Onset.canvas)
        }
        try sourceBoard(to: directory)
        if CommandLine.arguments.contains("--stills") { return }
        let frames = directory.appending(path: "frames", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: frames, withIntermediateDirectories: true)
        var last = Buddy.idle.shape()
        for (index, pose) in (poses + [.idle]).enumerated() {
            let turn = Buddy.Turn(from: last, to: pose, start: 0)
            for i in 0..<42 {
                let t = Double(i) / 30
                let volume = (sin(12 * t) + 1) / 2
                last = index == 0 ? Buddy.glance(min(1, t), left: true) : turn.sample(at: t, voice: volume)
                let shape = last, act = Buddy.Life().act(pose, age: t, at: t, voice: volume)
                try write(to: frames, name: String(format: "character-%04d", index * 42 + i),
                          size: CGSize(width: 720, height: 540), scheme: .dark) {
                    VStack(spacing: 60) {
                        Canvas { context, area in
                            context.withCGContext { cg in
                                cg.translateBy(x: area.width / 2, y: area.height / 2)
                                cg.scaleBy(x: 1, y: -1)
                                shape.draw(act, at: .zero, width: 220, in: cg)
                            }
                        }.frame(width: 440, height: 380)
                        Text(names[index % names.count]).font(Type.page)
                    }.foregroundStyle(Onset.text).frame(maxWidth: .infinity, maxHeight: .infinity).background(Color.black)
                }
            }
        }
        let notch = book.notch!.size
        var previous: PillView.Frame?
        var change: (from: PillView.Frame, start: Double, height: CGFloat)?
        var turn = Buddy.Turn.arrival(.listening, at: 0)
        for i in 0..<234 {
            let time = Double(i) / 30
            let state: PillState
            var words = ""
            if i < 70 {
                state = .talking
                words = question.split(separator: " ").prefix(max(0, (i - 10) / 9)).joined(separator: " ")
            } else if i < 116 {
                state = .alert(thinking)
                words = question
            } else {
                var part = reply
                if i < 184 {
                    part.line = reply.line.split(separator: " ").prefix(1 + (i - 116) / 4).joined(separator: " ")
                    part.step = .nothing
                    part.button = ""
                }
                state = .alert(part)
            }
            let voice = Array(BarPicture.voice[(i % 21)...].prefix(5))
            if let next = state.buddy, next != turn.to {
                turn = Buddy.Turn(from: turn.sample(at: time, voice: Waveform.strength(voice.last ?? 0)), to: next, start: time)
            }
            let face = PillView.Face(state: state, words: words, notch: notch)
            let target = PillView.Frame.settled(face)
            if change?.height != face.height {
                change = (previous ?? .opening(face), time, face.height)
            }
            let frame = change.map { $0.from.toward(target, fraction: (time - $0.start) / PillView.morph) } ?? target
            previous = frame
            var bar = BarPicture(frame: frame)
            bar.levels = voice
            bar.moment = (turn, time)
            try write(to: frames, name: String(format: "flow-%04d", i), size: CGSize(width: 624, height: 244), scheme: .dark) {
                ScreenTop(bar: bar)
            }
        }
    }
}
#endif
