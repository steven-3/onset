import SwiftUI

// Only the camera housing is illustrative. The app uses AppKit's safe areas.
private let book = ScreenLayout(usable: CGRect(x: 0, y: 60, width: 1512, height: 884),
                                notch: CGRect(x: 656, y: 944, width: 200, height: 38))
private let display = ScreenLayout(usable: CGRect(x: 0, y: 60, width: 1920, height: 996), notch: nil)

private struct BarSample: NSViewRepresentable {
    let frame: PillView.Frame
    let attachment: CGFloat

    func makeNSView(context: Context) -> PillView {
        let state = frame.layers.last?.face.state ?? .listening(.hold, "Clean")
        let view = PillView(state, levels: [0.03, 0.14, 0.28, 0.10, 0.02], initial: frame)
        view.attachmentWidth = attachment
        view.appearance = NSAppearance(named: context.environment.colorScheme == .dark ? .darkAqua : .aqua)
        return view
    }

    func updateNSView(_ view: PillView, context: Context) {}
}

private struct NotchPreview: View {
    let frame: PillView.Frame
    var screen = book

    var body: some View {
        let bar = screen.recordingFrame(avoiding: nil)
        let notch = screen.notch ?? CGRect(x: screen.usable.midX, y: screen.usable.maxY, width: 0, height: 24)
        ZStack(alignment: .top) {
            Onset.desktop
            Onset.rail.padding(.top, notch.height)
            Onset.canvas.padding(.top, notch.height + 56)
            Color.black.frame(width: notch.width, height: notch.height)
                .clipShape(UnevenRoundedRectangle(bottomLeadingRadius: 12, bottomTrailingRadius: 12))
            BarSample(frame: frame, attachment: notch.width)
                .frame(width: bar.width, height: bar.height)
                .shadow(color: .black.opacity(0.18), radius: 6, y: 3)
                .offset(x: bar.midX - screen.usable.midX, y: notch.maxY - bar.maxY)
        }.frame(width: 624, height: 128)
    }
}

extension SnapshotRenderer {
    static func motion(to directory: URL) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        typealias Frame = PillView.Frame
        let listening = PillState.listening(.hold, "Clean")
        let short = "Could you send"
        let clause = "Could you send the revised proposal to the design team"
        let sentence = clause + " before our meeting tomorrow morning?"
        let revision = "Could you send the revised schedule to the design team before our meeting tomorrow morning?"
        let long = revision + " We need time to review the estimates and confirm the dates with everyone."
        let badge = Frame.settled(.init(state: listening))
        let phrase = Frame.settled(.init(state: listening, words: short))
        let wide = Frame.settled(.init(state: listening, words: clause))
        let full = Frame.settled(.init(state: listening, words: sentence))
        let revised = Frame.settled(.init(state: listening, words: revision))
        let overflow = Frame.settled(.init(state: listening, words: long))
        let working = Frame.settled(.init(state: .working("Transcribing…"), words: sentence))
        let inserted = Frame.settled(.init(state: .inserted(.app("Notes"))))
        let states: [(String, Frame)] = [
            ("Instant", .seed), ("Listening", badge), ("Words", phrase), ("Wide", wide), ("Two lines", full),
            ("Overflow", overflow), ("Finalizing", working), ("Inserted", inserted),
            ("Error", .settled(.init(state: .error("Microphone disconnected. Select another device.")))),
            ("Hands-free", .settled(.init(state: .listening(.handsFree, "Clean"), words: sentence))),
            ("Locked", .settled(.init(state: .listening(.handsFree, "Clean")))),
            ("Processing", .settled(.init(state: .working("Transcribing…")))),
            ("Clipboard", .settled(.init(state: .inserted(.clipboard)))),
            ("Permission", .settled(.init(state: .permission(.microphone)))),
            ("Model", .settled(.init(state: .noModel))),
            ("Hint", .settled(.init(state: .hint("Right ⌥", "Clean")))),
            ("Arabic", .settled(.init(state: listening, words: "هل نلتقي غدًا؟")))
        ]
        try write(to: directory, name: "states", size: CGSize(width: 1376, height: 128 * states.count), scheme: .light) {
            VStack(spacing: 0) {
                ForEach(states.indices, id: \.self) { index in
                    HStack(spacing: 0) {
                        Text(states[index].0).frame(width: 128)
                        NotchPreview(frame: states[index].1)
                        NotchPreview(frame: states[index].1, screen: display).environment(\.colorScheme, .dark)
                    }
                }
            }.font(Type.label).foregroundStyle(Onset.text).background(Onset.canvas)
        }
        for (index, item) in states.enumerated() {
            let name = String(format: "%02d-", index + 1) + item.0.lowercased().replacingOccurrences(of: " ", with: "-")
            try writePair(to: directory, name: name, size: CGSize(width: 1248, height: 256)) {
                NotchPreview(frame: item.1).scaleEffect(2)
            }
        }
        let locked = PillState.listening(.handsFree, "Clean")
        let locking = full.toward(.settled(.init(state: locked, words: sentence)), fraction: 30 / 190)
        let partial = Frame.settled(.init(state: locked, words: sentence + " Yes"))
        let corrected = Frame.settled(.init(state: listening, words: clause + " before our meeting tomorrow evening?"))
        for (name, start, end) in [("appearing", Frame.seed, badge), ("words", badge, phrase),
                                   ("widen", phrase, wide), ("fill", wide, full), ("revision", full, revised),
                                   ("scroll", revised, overflow), ("state", full, inserted),
                                   ("locking", locking, partial), ("correction", full, corrected)] {
            let times = name == "locking" || name == "correction" ? [0, 1, 30, 60, 100, 190] : [0, 30, 60, 100, 145, 190]
            try writePair(to: directory, name: name, size: CGSize(width: 1080, height: 1152)) {
                VStack(spacing: 0) {
                    ForEach(times, id: \.self) { ms in
                        let fraction = CGFloat(ms) / (1000 * PillView.morph)
                        HStack(spacing: 0) {
                            Text("\(ms) ms").monospacedDigit().frame(width: 96)
                            NotchPreview(frame: start.toward(end, fraction: fraction))
                        }
                    }
                }.font(Type.label).foregroundStyle(Onset.text).background(Onset.canvas)
                    .scaleEffect(1.5)
            }
        }
        let menu = MenuPopover(open: { _ in }, setup: {}, demo: {}, correct: {})
        let store = Store(MockEngineClient())
        let samples = [0, 30, 60, 100, 145, 180]
        try writePair(to: directory, name: "mode", size: CGSize(width: 920, height: 720)) {
            VStack(spacing: 20) {
                ForEach(samples, id: \.self) { ms in
                    HStack {
                        Text("\(ms) ms").monospacedDigit().frame(width: 76)
                        menu.modes(store, at: 1 + Motion.curve.value(at: Double(ms) / 180))
                            .frame(width: LayoutSize.popover - 2 * Space.menu)
                    }
                }
            }.onset(store).scaleEffect(2).frame(width: 920, height: 720).background(Onset.canvas)
        }
        try writePair(to: directory, name: "opening", size: CGSize(width: 1248, height: 1000)) {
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
                            }.frame(width: 416, height: 500)
                                .overlay(alignment: .topLeading) {
                                    Text("\(ms) ms").font(Type.body).monospacedDigit().padding(Space.gap)
                                }
                        }
                    }
                }
            }.onset(store).background(Onset.desktop)
        }
        try writePair(to: directory, name: "menu", size: CGSize(width: 940, height: 1032)) {
            VStack(spacing: 0) {
                Image(nsImage: Glyph.idle.image).frame(height: 39)
                menu
                Spacer(minLength: 0)
            }.onset(store).frame(width: 470, height: 516).background(Onset.desktop).scaleEffect(2)
        }
    }
}
