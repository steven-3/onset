import SwiftUI

// Only the proof sheets have fixed canvases. Their contents are the production views.
extension SnapshotRenderer {
    static func boards(to folder: URL) throws {
        let fixtures = try RenderFixtures(in: folder)
        let normal = try fixtures.store(.typical)
        func board(_ name: String, _ width: CGFloat, _ height: CGFloat, store: Store,
                   paired: Bool = true, @ViewBuilder _ content: () -> some View) throws {
            let size = CGSize(width: width, height: height)
            let view = ZStack { Onset.desktop; content() }.onset(store).environment(\.appearsActive, true)
            if paired {
                try writePair(to: folder, name: "v3-" + name, size: size) { view }
            } else {
                try write(to: folder, name: "v3-" + name, size: size, scheme: .dark) { view }
            }
        }
        func menu() -> some View { MenuPopover(open: { _ in }, setup: {}, demo: {}, correct: {}) }
        try board("popover", 440, 526, store: normal) { menu() }
        try board("popover-fresh", 440, 394, store: fixtures.store(.noModel)) { menu() }
        try board("popover-permission", 440, 414, store: fixtures.store(.microphone)) { menu() }
        let denied = try fixtures.store(.microphone)
        let needsModel = try fixtures.store(.noModel)
        try board("popover-accents", 1272, 582, store: normal, paired: false) {
            HStack(spacing: Space.page) {
                menu()
                menu().environment(denied)
                menu().environment(needsModel)
            }
        }
        try board("recording", 1140, 872, store: normal) {
            StripExamples(store: normal, sample: fixtures.sample, annotated: true)
        }
        if let entry = normal.history.first, let word = normal.vocabulary.first(where: { $0.term == "SwiftUI" }),
           let heard = word.heardAs.first {
            try board("correction", 478, 342, store: normal) {
                VStack(spacing: Space.section) {
                    CorrectionView(state: .correction(entry.id, heard: heard, replacement: word.term))
                    CorrectionView(state: .remembered(word.term))
                }
            }
        }
        if let model = normal.catalog.first(where: { $0.kind == .speech && $0.id != normal.activeModel?.id }) {
            normal.engine.observer?(.downloadProgress(DownloadProgress(modelId: model.id,
                downloadedBytes: model.sizeBytes * 62 / 100, totalBytes: model.sizeBytes, phase: .downloading)))
        }
        for section in SectionName.allCases {
            normal.section = section
            let paired = section != .providers && section != .settings
            let name = section.rawValue.lowercased() + (paired ? "" : "-dark")
            try board(name, 1008, 712, store: normal, paired: paired) {
                Workspace().frame(width: LayoutSize.window.width, height: LayoutSize.window.height).windowSurface()
            }
        }
        let steps: [(String, SetupStep, Scenario)] = [
            ("1-welcome", .welcome, .fresh), ("2a-microphone", .access, .fresh),
            ("2b-accessibility", .access, .accessibility), ("2c-input-monitoring", .access, .monitoring),
            ("2d-allowed", .access, .typical), ("3-model", .model, .noModel), ("4-test", .test, .typical)
        ]
        for (name, step, scenario) in steps {
            let store = try fixtures.store(scenario)
            if step == .test, let entry = store.history.first { store.engine.observer?(.dictationFinished(entry)) }
            try board("setup-" + name + "-dark", 728, 612, store: store, paired: false) {
                Setup(step: step, text: store.lastEntry?.finalText ?? "", finish: {}).windowSurface()
            }
        }
        try board("components", 1344, 1052, store: fixtures.store(.downloading)) { ControlExamples() }
        // Compare the final identity with each proposal in its original presentation frame.
        for (name, height) in [("explore", 824), ("pitch", 804),
                               ("round2", 920), ("round3", 956)] {
            try board("logo-" + name, 1424, CGFloat(height), store: normal, paired: false) {
                if name == "round3" { IdentitySelection() } else { IdentityExamples() }
            }
        }
    }
}

struct PillExample: NSViewRepresentable {
    let state: PillState
    let sample: CaptureSample?

    func makeNSView(context: Context) -> PillView {
        PillView(state, words: sample?.rawText ?? "", levels: sample?.levels ?? [])
    }

    func updateNSView(_ view: PillView, context: Context) {}
}

struct StripExamples: View {
    let store: Store
    let sample: CaptureSample?
    var annotated = false

    var body: some View {
        let mode = store.currentMode
        let destination = store.history.lazy.compactMap(\.destinationName).first
        let examples: [(String, PillState, String)] = [
            ("Idle hint", .hint(store.settings.hotkey.display, mode), "After setup or shortcut change."),
            ("Listening", .listening(.hold, mode), "Release to insert. Esc cancels."),
            ("Hands-free", .listening(.handsFree, mode), "Stop inserts. Cancel discards."),
            ("Processing", .working("Transcribing…"), "Show the current stage."),
            ("Done", .inserted(.app(destination)), "Name the app when available."),
            ("Clipboard", .inserted(.clipboard), "Confirm where the text went."),
            ("Permission", .permission(.microphone), "Link to the blocked permission."),
            ("Missing model", .noModel, "Open the speech model list."),
            ("Failed", .error("Microphone disconnected. Choose another input in Settings."), "Hover for the full error.")
        ]
        if annotated {
            VStack(alignment: .leading, spacing: 0) {
                Text("Onset recording bar").captionLabel()
                HStack {
                    Text("Dictation feedback").font(Type.page)
                    Spacer()
                    Text("Up to 544 × 64 pt below the menu bar").font(Type.small).foregroundStyle(Onset.secondary)
                }.frame(height: ProofSize.stripHeader)
                ForEach(examples.indices, id: \.self) { i in
                    let example = examples[i]
                    HStack(spacing: 0) {
                        Text(String(format: "%02d", i + 1)).font(Type.small).muted().frame(width: ProofSize.index, alignment: .leading)
                        Text(example.0).font(Type.label.weight(.medium)).frame(width: ProofSize.label, alignment: .leading)
                        PillExample(state: example.1, sample: sample).fixedSize()
                        Spacer()
                        Text(example.2).foregroundStyle(Onset.secondary).frame(width: ProofSize.note, alignment: .leading)
                    }.frame(height: ProofSize.stripRow)
                }
            }.padding(.horizontal, Space.group).offset(y: -Space.inset)
        } else {
            let states = examples.map(\.1) + [.working("Rewriting…"), .working("Inserting…"), .working("Copying…"),
                .permission(.accessibility), .permission(.inputMonitoring), .error(Scenario.engineError), .inserted(.app(nil))]
            HStack(alignment: .top, spacing: Space.page) {
                ForEach(0..<2, id: \.self) { column in
                    VStack(spacing: Space.menu) {
                        ForEach(states.indices.filter { $0 % 2 == column }, id: \.self) { index in
                            PillExample(state: states[index], sample: sample).fixedSize()
                        }
                    }
                }
            }
        }
    }
}


private struct ControlExamples: View {
    @Environment(Store.self) private var store
    @Environment(\.colorScheme) private var appearance
    private enum Segment: String, CaseIterable { case casual = "Casual", clean = "Clean" }

    private func row(_ title: String, @ViewBuilder content: @escaping (Interaction) -> some View) -> some View {
        HStack(spacing: 0) {
            Text(title).font(Type.label.weight(.medium)).foregroundStyle(Onset.secondary).frame(width: ProofSize.rowName, alignment: .leading)
            ForEach(Interaction.allCases, id: \.self) { state in
                content(state).disabled(state == .disabled).environment(\.previewInteraction, state)
                    .frame(width: ProofSize.column, alignment: .leading)
            }
        }.frame(height: ProofSize.controlRow).overlay(alignment: .top) { Rule() }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Onset controls").captionLabel()
            HStack {
                Text("Components and states").font(Type.page)
                Spacer()
                Text(appearance == .dark ? "Charcoal" : "Off-white").font(Type.small).muted()
            }.frame(height: ProofSize.heading).overlay(alignment: .bottom) { Rule() }
            HStack(spacing: 0) {
                ForEach(Interaction.allCases, id: \.self) { state in
                    Text(state.rawValue).captionLabel().frame(width: ProofSize.column, alignment: .leading)
                }
            }.padding(.leading, ProofSize.rowName).frame(height: ProofSize.controlHeader)
            row("Primary button") { _ in Button {} label: { Text("Save changes").frame(width: ProofSize.button) }.action() }
            row("Secondary") { _ in Button {} label: { Label("Download", systemImage: "arrow.down").frame(width: ProofSize.button) } }
            row("Toggle") { state in
                HStack(spacing: Space.gap) {
                    Toggle("Enable", isOn: .constant(state == .active))
                    Text(state == .disabled ? "Unavailable" : state == .active ? "On" : "Off")
                        .foregroundStyle(state == .disabled ? Onset.muted : Onset.secondary)
                }
            }
            row("Input") { state in
                SearchField(title: "Find a word", query: .constant(state == .active ? "SwiftUI" : ""), width: ProofSize.field)
            }
            row("Segmented") { state in
                Segments(items: Segment.allCases, selection: .constant(state == .active ? .clean : .casual), label: "Mode")
                    .frame(width: ProofSize.field)
            }
            row("List row") { state in
                Button {} label: {
                    Label("History", systemImage: SectionName.history.symbol)
                        .fontWeight(state == .active ? .semibold : .regular)
                        .padding(.leading, Space.gap).frame(width: ProofSize.field, height: LayoutSize.primary, alignment: .leading)
                        .selectionFill(state == .active)
                }.buttonStyle(QuietButton())
            }
            row("Badge") { state in
                if state == .active { Text("Active").pill() }
                else {
                    Text(state == .normal ? "Learned" : state == .hover ? "Manual" : state == .focus ? "On device" : "Paused")
                        .font(Type.small).padding(.horizontal, Space.small).frame(height: LayoutSize.badge).card(Radius.badge)
                }
            }
            row("Key cap") { _ in Button {} label: { Keycap(text: store.settings.hotkey.display) }.buttonStyle(QuietButton()) }
            row("Progress") { _ in
                if let download = store.progress.values.first, let bytes = download.totalBytes, bytes > 0 {
                    let fraction = Double(download.downloadedBytes) / Double(bytes)
                    HStack {
                        ProgressView(value: fraction).progressViewStyle(OnsetProgress()).frame(width: ProofSize.progress)
                        Text(fraction, format: .percent).font(Type.small)
                    }
                }
            }
            Rule()
            Text("Badges are labels. The examples show their meanings. For downloads, hover and focus apply to Cancel.")
                .muted().frame(height: ProofSize.caption)
            HStack(spacing: Space.group) {
                VStack(alignment: .leading, spacing: Space.menu) {
                    Text("Empty history").captionLabel()
                    Text("No dictations yet").font(Type.section)
                    Text("Hold your shortcut in a text field. Your dictations will appear here.").font(Type.label)
                    HStack { Keycap(text: store.settings.hotkey.display); Text("Hold to talk") }.frame(height: LayoutSize.control)
                }.frame(maxWidth: .infinity, alignment: .leading)
                VStack(alignment: .leading, spacing: Space.menu) {
                    Text("Download error").captionLabel(Onset.danger)
                    Label("Not enough space", systemImage: "exclamationmark.triangle").font(Type.section)
                    Text("Free up space on this Mac, then try the download again.").font(Type.label)
                    HStack { Button("Try again") {}.action(); Button("Manage storage") {} }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }.frame(height: ProofSize.examples)
            Spacer()
            Rule()
            Text("Keyboard focus follows the outline of the control.")
                .font(Type.small).muted().frame(height: ProofSize.controlRow)
        }.padding(.top, Space.page).padding(.horizontal, Space.setup).padding(.bottom, Space.menu).background(Onset.canvas)
    }
}

private struct MarkPlate: View {
    let size: CGFloat
    let dark: Bool
    var body: some View {
        (dark ? Onset.reversed : Onset.positive).frame(width: size, height: size)
            .mask(Image(nsImage: NSImage(named: "Mark")!).resizable())
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(dark ? Onset.positive : Onset.reversed)
    }
}

private struct DockProof: View {
    let size: CGFloat
    var body: some View {
        Image(nsImage: NSImage(named: "Onset.icns") ?? NSApp.applicationIconImage).resizable()
            .frame(width: size, height: size)
    }
}

private struct MenuProof: View {
    let dark: Bool
    var body: some View {
        HStack(spacing: 0) {
            ForEach(Glyph.allCases, id: \.self) { glyph in
                Image(nsImage: glyph.image).renderingMode(.template)
                    .foregroundStyle(dark ? Onset.reversed : Onset.positive).frame(maxWidth: .infinity)
            }
        }.frame(maxHeight: .infinity).background(dark ? Onset.positive : Onset.reversed)
    }
}

private struct IdentitySelection: View {
    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Onset").font(.system(size: ProofSize.studyTitle, weight: .semibold))
                Text("Mark studies").font(.system(size: ProofSize.studyTitle)).muted()
                Spacer()
                Text("App icon   128 px       Menu bar   16 px").font(Type.body)
            }.frame(height: ProofSize.studyHeader)
            Spacer()
            HStack(spacing: Space.gap) {
                ForEach(1...5, id: \.self) { index in
                    VStack(spacing: 0) {
                        HStack {
                            Text(String(format: "%02d", index)).font(Type.body).muted()
                            Text("Pitch").font(Type.blocker)
                        }.frame(maxWidth: .infinity, minHeight: ProofSize.studyTitle, alignment: .leading)
                        MarkPlate(size: ProofSize.studyMark, dark: true).frame(height: ProofSize.studySwatch)
                        MarkPlate(size: ProofSize.studyMark, dark: false).frame(height: ProofSize.studySwatch)
                        DockProof(size: ProofSize.mediumIcon).frame(width: ProofSize.studyColumn, height: ProofSize.iconRow).background(Onset.iconPlate).padding(.top, Space.gap)
                        HStack(spacing: Space.inset) {
                            Brand(size: ProofSize.signature)
                            Text("Onset").font(.system(size: ProofSize.signatureType, weight: .semibold)).tracking(-ProofSize.signatureType * 0.052)
                        }.frame(width: ProofSize.studyColumn, height: ProofSize.signatureRow).background(Onset.signaturePlate).padding(.vertical, Space.gap)
                        MenuProof(dark: true).frame(height: ProofSize.menuRow)
                        MenuProof(dark: false).frame(height: ProofSize.menuRow)
                    }.frame(width: ProofSize.studyColumn)
                }
            }
        }.padding(.horizontal, Space.block).padding(.top, ProofSize.studyTop).padding(.bottom, ProofSize.studyBottom).background(Onset.canvas)
    }
}

private struct IdentityExamples: View {
    var body: some View {
        VStack(alignment: .leading, spacing: Space.large) {
            VStack(alignment: .leading, spacing: Space.gap) {
                Text("Onset mark").captionLabel()
                Text("Pitch").font(.system(size: ProofSize.identityTitle, weight: .semibold))
                Rule()
            }.frame(height: ProofSize.identityHeader)
            HStack(alignment: .top, spacing: Space.page) {
                VStack(spacing: Space.row) {
                    HStack(spacing: 0) {
                        MarkPlate(size: ProofSize.mark, dark: true)
                        MarkPlate(size: ProofSize.mark, dark: false)
                    }.frame(height: ProofSize.swatch)
                    HStack(spacing: Space.gap) {
                        Brand(size: ProofSize.displayMark)
                        Text("Onset").font(.system(size: ProofSize.displayType, weight: .semibold)).tracking(-ProofSize.displayType * 0.043)
                    }.frame(width: ProofSize.leftColumn, height: ProofSize.displayRow).background(Onset.panel)
                    Spacer()
                    Text("Menu bar / 16 px / Template").captionLabel().frame(maxWidth: .infinity, alignment: .leading)
                    VStack(spacing: 0) {
                        MenuProof(dark: true)
                        MenuProof(dark: false)
                    }.frame(height: ProofSize.templates)
                    HStack(spacing: 0) {
                        ForEach(["Idle", "Listening", "Processing", "Error"], id: \.self) { title in
                            Text(title).font(Type.small).frame(maxWidth: .infinity)
                        }
                    }.frame(height: ProofSize.identityTitle)
                }.frame(width: ProofSize.leftColumn)
                VStack(alignment: .leading, spacing: Space.row) {
                    HStack(spacing: Space.row) {
                        DockProof(size: ProofSize.master).frame(width: ProofSize.masterWidth, height: ProofSize.masterHeight).background(Onset.proofPlate)
                        VStack(spacing: Space.row) {
                            ForEach([ProofSize.mediumIcon, ProofSize.smallIcon], id: \.self) { size in
                                DockProof(size: size).frame(width: ProofSize.detailWidth, height: ProofSize.detailHeight).background(Onset.proofPlate)
                            }
                        }
                    }
                    Text("macOS / 418 px face on 512 px canvas / no baked shadow").font(Type.small).muted()
                }
            }.frame(height: ProofSize.identityBody)
        }.padding(.horizontal, Space.block).frame(maxHeight: .infinity).background(Onset.canvas)
    }
}

// Proof sheet geometry is independent of the native control sizes.
private enum ProofSize {
    static let stripHeader: CGFloat = 66, index: CGFloat = 39, label: CGFloat = 223
    static let note: CGFloat = 218, stripRow: CGFloat = 81, rowName: CGFloat = 174
    static let column: CGFloat = 216, controlRow: CGFloat = 58, heading: CGFloat = 68
    static let controlHeader: CGFloat = 52, button: CGFloat = 113, field: CGFloat = 184
    static let progress: CGFloat = 116, caption: CGFloat = 95, examples: CGFloat = 185
    static let studyTitle: CGFloat = 48, studyHeader: CGFloat = 74, studyMark: CGFloat = 124
    static let mediumIcon: CGFloat = 128, studyColumn: CGFloat = 256, iconRow: CGFloat = 172
    static let signature: CGFloat = 42, signatureType: CGFloat = 44, signatureRow: CGFloat = 104
    static let menuRow: CGFloat = 40, identityTitle: CGFloat = 36, identityHeader: CGFloat = 84
    static let mark: CGFloat = 140, swatch: CGFloat = 230, displayType: CGFloat = 71
    static let leftColumn: CGFloat = 500, displayRow: CGFloat = 154, templates: CGFloat = 96
    static let master: CGFloat = 512, masterWidth: CGFloat = 540, masterHeight: CGFloat = 564
    static let detailWidth: CGFloat = 240, detailHeight: CGFloat = 274, identityBody: CGFloat = 624
    static let studyTop: CGFloat = 25, studyBottom: CGFloat = 38, smallIcon: CGFloat = 32
    static let displayMark: CGFloat = 68, studySwatch: CGFloat = 184
}
