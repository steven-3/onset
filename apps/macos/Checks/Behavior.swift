#if BEHAVIOR
import InflectCore
import SwiftUI

struct Behavior {
    static func press(_ name: String) throws {
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }),
              !window.canBecomeKey, !window.canBecomeMain,
              let button = window.contentView?.subviews.first(where: { $0.accessibilityRole() == .button && $0.accessibilityLabel() == name })
        else {
            let there = NSApp.windows.filter { $0.isVisible && $0.contentView is PillView }.map { $0.contentView!.subviews.compactMap { $0.accessibilityLabel() } }
            throw EngineFailure(message: "No non-activating pill with \(name), but \(there)")
        }
        if name == "Stop" {
            precondition(button.accessibilityPerformPress())
            return
        }
        let center = button.convert(CGPoint(x: button.bounds.midX, y: button.bounds.midY), to: nil)
        click(center, in: window)
    }

    static func click(_ center: CGPoint, in window: NSWindow) {
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            let event = NSEvent.mouseEvent(with: type, location: center, modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!
            window.sendEvent(event)
        }
    }

    static func elements(_ view: NSObject) -> [NSObject] {
        guard view.responds(to: NSSelectorFromString("accessibilityChildren")),
              let children = view.value(forKey: "accessibilityChildren") as? [NSObject] else { return [] }
        return children + children.flatMap { elements($0) }
    }

    private final class MenuRows: @unchecked Sendable { nonisolated(unsafe) var titles: [String]? }

    /// Opens the menu with this accessibility label, or the menu button showing this value, and
    /// returns the row names AppKit was given.
    private static func menuRows(_ label: String, under root: NSObject, in window: NSWindow) async throws -> [String] {
        await Task.detached {
            var windows: CFTypeRef?
            _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
        }.value
        try await Task.sleep(for: .milliseconds(250))
        let frames = elements(root).filter {
            $0.value(forKey: "accessibilityLabel") as? String == label ||
                ($0.value(forKey: "accessibilityRole") as? String == NSAccessibility.Role.menuButton.rawValue &&
                    $0.value(forKey: "accessibilityValue") as? String == label)
        }.compactMap { $0.value(forKey: "accessibilityFrame") as? CGRect }.filter { !$0.isEmpty }
        guard let frame = frames.last else { throw EngineFailure(message: "Missing menu " + label) }
        let rows = MenuRows()
        let watch = NotificationCenter.default.addObserver(forName: NSMenu.didBeginTrackingNotification, object: nil, queue: nil) { note in
            guard let menu = note.object as? NSMenu else { return }
            rows.titles = menu.items.filter { !$0.isSeparatorItem && !$0.isSectionHeader }.map(\.title)
            // The open menu runs its own event loop, so close it from a timer that loop services.
            RunLoop.main.add(Timer(timeInterval: 0.1, repeats: false) { _ in menu.cancelTracking() }, forMode: .common)
        }
        defer { NotificationCenter.default.removeObserver(watch) }
        click(window.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY)), in: window)
        try await Task.sleep(for: .milliseconds(400))
        guard let titles = rows.titles else { throw EngineFailure(message: "Menu \(label) did not open") }
        return titles
    }

    // Use a separate app instance to take focus without posting clicks to the user's desktop.
    private static func switchAway(from popover: StatusPopover) async throws {
        // Behind the lock screen macOS gives no app focus, so this step says nothing there.
        let session = CGSessionCopyCurrentDictionary() as? [String: Any]
        if session?["CGSSessionScreenIsLocked"] as? Bool == true {
            popover.close()
            return print("NOT CHECKED switching apps dismisses the popover: the screen is locked")
        }
        let config = NSWorkspace.OpenConfiguration()
        config.createsNewApplicationInstance = true
        config.arguments = ["--outside-probe"]
        config.environment = ProcessInfo.processInfo.environment
        let probe = try await NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: config)
        defer { probe.terminate() }
        NSApp.yieldActivation(to: probe)
        probe.activate()
        // A second copy of the app takes seconds to start on a busy Mac.
        for _ in 0..<200 {
            if probe.isActive && !popover.isShown { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        guard probe.isActive else { throw EngineFailure(message: "Outside probe did not take focus") }
        guard !popover.isShown else { throw EngineFailure(message: "Popover stayed open after switching apps") }
        print("PASS switching apps dismissed the popover after using All modes")
    }

    private static func checkMenuRows(_ store: Store) async throws {
        let screen = NSScreen.screens[0]
        let visible = ScreenLayout(screen).usable
        let popover = StatusPopover()
        // As the app does when the popover opens.
        store.lookAtAppInFront()
        popover.present(MenuPopover(open: { _ in }, setup: {}, demo: {}).onset(store),
                        for: CGRect(x: visible.midX - 16, y: visible.maxY + 4, width: 32, height: 22), on: screen)
        try await Task.sleep(for: .milliseconds(350))
        guard let host = popover.contentViewController?.view, let window = host.window else {
            throw EngineFailure(message: "Menu did not open")
        }
        let modes = try await menuRows("All modes", under: host, in: window)
        guard popover.isShown else { throw EngineFailure(message: "Opening All modes closed the popover") }
        precondition(store.pickedName == "Auto", "A new install does not start on Auto")
        for name in ["Prompt", "Professional", "Casual", "Clean", "Auto"] {
            guard let button = elements(host).first(where: { $0.value(forKey: "accessibilityLabel") as? String == name }),
                  let frame = button.value(forKey: "accessibilityFrame") as? CGRect, !frame.isEmpty
            else { throw EngineFailure(message: "Missing mode button " + name) }
            click(window.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY)), in: window)
            try await Task.sleep(for: .milliseconds(250))
            let line = name == "Auto" ? "Clean in Notes" : name + " in every app"
            guard store.pickedName == name, store.modeInUse == line else {
                throw EngineFailure(message: "Picking \(name) gave \(store.pickedName), \(store.modeInUse)")
            }
        }
        print("PASS Auto and all four modes switch with one click, and the menu says what a dictation becomes")
        try await switchAway(from: popover)
        let expected = ["Auto"] + store.settings.modes.map(\.name) + ["Manage modes…"]
        guard modes == expected else { throw EngineFailure(message: "Mode menu rows \(modes), expected \(expected)") }

        let panel = NSPanel(contentRect: CGRect(origin: .zero, size: LayoutSize.window),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        let page = NSHostingView(rootView: SettingsPage().onset(store))
        panel.contentView = page
        panel.orderFrontRegardless()
        defer { panel.orderOut(nil) }
        // A settings row hides its control's label, so the menu is found by the microphone it shows.
        let microphones = try await menuRows(store.currentMic, under: page, in: panel)
        let named = store.microphones.filter(\.isDefault).map(\.name) + store.microphones.filter { !$0.isDefault }.map(\.name)
        guard microphones == named else { throw EngineFailure(message: "Microphone menu rows \(microphones), expected \(named)") }
        print("PASS the mode and microphone menus name every row")
    }

    /// The menu's mode bar names Auto, Casual, Clean, Professional and Prompt, each with room on both sides of
    /// its name in its slot. A picture shows the bar with each one selected.
    private static func checkModeBar() throws {
        let shown = MockEngineClient().settings.modes.filter { !$0.custom }
        guard shown.map(\.name) == ["Casual", "Clean", "Professional", "Prompt"] else {
            throw EngineFailure(message: "Mode bar \(shown.map(\.name))")
        }
        // The names never shrink, so the bar is as wide as they need.
        let needed = NSHostingView(rootView: ModeBar(manage: {}).fixedSize().onset(Store(MockEngineClient()))).fittingSize.width
        let available = LayoutSize.popover - 2 * Space.row
        guard needed <= available else { throw EngineFailure(message: "The mode bar needs \(needed) of \(available) points") }
        let pictures = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appending(path: ".build/Checks")
        try FileManager.default.createDirectory(at: pictures, withIntermediateDirectories: true)
        let stores = ([.auto] + shown.map(\.pick)).map { pick in
            let client = MockEngineClient()
            client.settings.pick(pick)
            return Store(client)
        }
        try SnapshotRenderer.writePair(to: pictures, name: "menu-modes", size: CGSize(width: LayoutSize.popover, height: 260)) {
            VStack(spacing: Space.gap) {
                ForEach(stores.indices, id: \.self) { index in
                    ModeBar(manage: {}).onset(stores[index])
                }
            }.padding(.horizontal, Space.row).frame(maxHeight: .infinity).background(Onset.canvas)
        }
        guard try RenderFixtures(in: pictures).store(.typical).settings.picked == .auto else {
            throw EngineFailure(message: "The engine does not start on Auto")
        }
        print("PASS the mode bar fits Auto, Casual, Clean, Professional and Prompt")
    }

    private static func checkMenu(_ store: Store) async throws {
        let screen = NSScreen.screens[0]
        let layout = ScreenLayout(screen)
        let visible = layout.usable
        let contents = MenuPopover(open: { _ in }, setup: {}, demo: {}).onset(store)
        for x in [visible.midX, visible.midX + 120, visible.maxX - 16, visible.minX + 16] {
            let button = CGRect(x: x - 16, y: visible.maxY + 4, width: 32, height: 22)
            let panel = StatusPopover()
            panel.present(contents, for: button, on: screen)
            try await Task.sleep(for: .milliseconds(350))
            guard let host = panel.contentViewController?.view, let window = host.window else {
                throw EngineFailure(message: "Menu did not open")
            }
            let popup = window.frame
            let area = window.convertToScreen(host.convert(host.bounds, to: nil))
            print("item", button, "popup", popup, "host", area, "fitting", host.fittingSize, "visible", visible)
            guard visible.contains(popup), popup.contains(area), area.height >= host.fittingSize.height,
                  popup.minX <= x, popup.maxX >= x, !layout.recordingFrame(avoiding: popup).intersects(popup)
            else { throw EngineFailure(message: "Popup clipped or overlaps the recording bar") }
            if x == visible.midX {
                for _ in 0..<2 {
                    store.togglePause()
                    try await Task.sleep(for: .milliseconds(400))
                    print("paused", store.paused, window.frame, host.bounds, host.fittingSize)
                    guard visible.contains(window.frame), host.bounds.height >= host.fittingSize.height else {
                        throw EngineFailure(message: "Menu escaped screen during resize")
                    }
                }
            }
            if x == visible.midX && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                panel.toggle()
                try await Task.sleep(for: .milliseconds(55))
                guard window.alphaValue < 1, window.alphaValue > 0 else {
                    throw EngineFailure(message: "Menu did not fade on close")
                }
                panel.toggle()
                try await Task.sleep(for: .milliseconds(250))
                guard panel.isShown && window.alphaValue == 1 else {
                    throw EngineFailure(message: "Menu did not reverse dismissal")
                }
                print("PASS reversed menu dismissal")
            }
            panel.performClose(nil)
            try await Task.sleep(for: .milliseconds(250))
            guard !panel.isShown else { throw EngineFailure(message: "Menu did not close") }
        }
        let book = ScreenLayout(usable: CGRect(x: 0, y: 60, width: 1800, height: 1070),
                                notch: CGRect(x: 800, y: 1130, width: 200, height: 39))
        for x: CGFloat in [16, 780, 1020, 1784] {
            let button = CGRect(x: x - 16, y: 1136, width: 32, height: 26)
            let anchor = book.anchor(for: button)
            precondition(anchor.minY == 1130 && anchor.midX == x)
        }
        let bar = book.recordingFrame(avoiding: nil)
        precondition(bar.midX == 900 && bar.maxY == 1122)
        for width: CGFloat in [412, 512, 800] {
            let usable = CGRect(x: 0, y: 0, width: width, height: 884)
            let layout = ScreenLayout(usable: usable, notch: nil)
            let item = CGRect(x: usable.midX - 16, y: usable.maxY, width: 32, height: 22)
            let menu = CGRect(x: usable.midX - 201, y: layout.anchor(for: item).minY - 458, width: 402, height: 458)
            let frame = layout.recordingFrame(avoiding: menu)
            precondition(usable.contains(menu) && !menu.intersects(frame) && frame.minY > usable.midY)
            precondition(frame.width >= 352 && frame.minX > usable.minX && frame.maxX < usable.maxX)
        }
        for width: CGFloat in [1280, 1512, 1920] {
            let usable = CGRect(x: -width, y: 80, width: width, height: 884)
            let notch = CGRect(x: usable.midX - 100, y: usable.maxY, width: 200, height: 38)
            for cutout in [nil, notch] {
                let layout = ScreenLayout(usable: usable, notch: cutout)
                let centered = layout.recordingFrame(avoiding: nil)
                precondition(centered.midX == usable.midX && centered.size == CGSize(width: 544, height: 64))
                precondition(centered.maxY == usable.maxY - 8)
                for x in [usable.minX, usable.midX - 201, usable.midX - 81, usable.maxX - 402] {
                    let menu = CGRect(x: x, y: usable.maxY - 458, width: 402, height: 458)
                    let frame = layout.recordingFrame(avoiding: menu)
                    precondition(usable.contains(frame) && !menu.intersects(frame))
                    precondition(frame.minX > usable.minX && frame.maxX < usable.maxX)
                    precondition(frame.minY > usable.midY && frame.maxY >= usable.maxY - 8)
                    precondition(frame.width >= 352 && frame.width <= 544)
                    if width >= 1512 { precondition(frame.width == 544) }
                }
            }
        }
        print("PASS menu placement and recording clearance")
    }

    /// A long History, paged, while dictations are saved.
    /// What the app says about the language model that rewrites: while none is installed, while it
    /// downloads, and once it is there.
    private static func checkLanguageModel() async throws {
        let engine = MockEngineClient()
        let model = ModelSpec(id: "rewriter", kind: .llm, name: "Rewriter 1.5B",
                              source: .huggingFace(repo: "example/rewriter", revision: "main", filename: "model.gguf"),
                              sizeBytes: 1_120_000_000, license: "MIT", languages: ["en"], recommended: true)
        engine.catalog.append(model)
        engine.settings.modes = engine.settings.modes.map { mode in
            var mode = mode
            if mode.kind == .clean { mode.polish = .rules }
            return mode
        }
        let store = Store(engine)

        // Only a mode the user wrote needs the model. Word rules write the others, also on Auto.
        precondition(store.settings.picked == .auto && store.languageModelOffer == nil, "Auto needs no language model")
        for id in ["clean", "prompt", "professional"] {
            store.pick(.mode(id: id))
            precondition(store.languageModelOffer == nil, "\(id) needs no language model")
        }
        guard let own = store.settings.modes.last(where: \.custom) else { throw EngineFailure(message: "No custom mode") }
        store.pick(own.pick)
        precondition(store.languageModelOffer?.id == model.id, "A mode of their own without a language model went unmentioned")
        engine.status = .noModel
        precondition(store.languageModelOffer == nil, "The offer stands beside a dictation that cannot start")
        engine.status = .ready

        let panel = NSPanel(contentRect: CGRect(origin: .zero, size: LayoutSize.window),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.orderFrontRegardless()
        defer { panel.orderOut(nil) }
        func words(_ view: some View, of shown: Store? = nil) async throws -> String {
            let page = NSHostingView(rootView: view.onset(shown ?? store))
            page.sizingOptions = []
            page.frame = CGRect(origin: .zero, size: LayoutSize.window)
            panel.setContentSize(LayoutSize.window)
            panel.contentView = page
            await Task.detached {
                var windows: CFTypeRef?
                _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
            }.value
            try await Task.sleep(for: .milliseconds(250))
            return visibleWords()
        }
        func visibleWords() -> String {
            guard let page = panel.contentView else { return "" }
            return elements(page).flatMap { element in
                ["accessibilityLabel", "accessibilityValue"].compactMap { element.value(forKey: $0) as? String }
            }.joined(separator: "\n")
        }
        func clickControl(_ name: String) async throws {
            guard let page = panel.contentView, let control = elements(page).first(where: {
                $0.value(forKey: "accessibilityIdentifier") as? String == name ||
                    $0.value(forKey: "accessibilityLabel") as? String == name
            }), let frame = control.value(forKey: "accessibilityFrame") as? CGRect, !frame.isEmpty else {
                throw EngineFailure(message: "Missing \(name) in\n\(visibleWords())")
            }
            click(panel.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY)), in: panel)
            try await Task.sleep(for: .milliseconds(250))
        }
        func expect(_ page: String, shows shown: [String] = [], hides hidden: [String] = [], _ when: String) throws {
            for text in shown where !page.contains(text) { throw EngineFailure(message: "\(when): missing \(text) in\n\(page)") }
            for text in hidden where page.contains(text) { throw EngineFailure(message: "\(when): shows \(text) in\n\(page)") }
        }
        let download = "Download " + model.name
        let keepsText = CoreCopy.languageModelKeepsText
        let none = languageModels(installed: [], chosen: nil)
        guard let needed = none.needed else { throw EngineFailure(message: "Nothing is said without a language model") }
        guard let custom = store.settings.modes.last(where: \.custom) else { throw EngineFailure(message: "No custom mode") }

        guard let activeSpeech = store.activeModel, let alternative = store.catalog.first(where: {
            $0.kind == .speech && $0.id != activeSpeech.id
        }) else { throw EngineFailure(message: "Need a choice of speech models") }
        let change = "Change " + activeSpeech.name
        try expect(await words(ModelsPage()), shows: [change], hides: [alternative.name], "Current speech model")
        try await clickControl(change)
        try expect(visibleWords(), shows: ["Download " + alternative.name], "Other speech models")

        store.openLanguageModels()
        precondition(store.section == .models && store.modelKind == .llm, "The language model is set up on Models")
        try expect(await words(ModelsPage()), shows: [CoreCopy.modelsSpeech, CoreCopy.modelsRewriting, CoreCopy.modelsServices,
                                                      none.about, download, modelsServicesAbout(connected: false)],
                   hides: ["Test the model"], "Models without a language model")
        try expect(await words(ModeEditor(mode: custom)), shows: [needed, download],
                   hides: [keepsText], "Mode editor without a model")
        try expect(await words(ModesPage()), shows: [needed], "Modes without a model")
        guard let prompt = store.settings.modes.first(where: { $0.kind == .prompt }) else { throw EngineFailure(message: "No Prompt mode") }
        try expect(await words(ModeEditor(mode: prompt)), shows: [keepsText], hides: [needed, download],
                   "Prompt without a model")
        let auto = store.settings.picked
        store.pick(prompt.pick)
        precondition(store.languageModelOffer == nil, "Prompt works without a language model")
        store.pick(auto)
        try expect(await words(HistoryPage()), shows: [CoreCopy.languageModelOffer, download], "History without a model")

        store.languageModelOffer.map { offered in _ = store.perform { try $0.download(offered) } }
        try await Task.sleep(for: .milliseconds(300))
        try expect(await words(HistoryPage()), shows: ["Cancel download of " + model.name],
                   hides: ["Don’t show this again"], "History during the download")
        store.cancelDownload(model.id)
        try expect(await words(HistoryPage()), shows: [download], "History after a cancelled download")

        var licensed = model
        licensed.license = "AGPL-3.0"
        guard modelLicense(license: model.license) == nil, let license = modelLicense(license: licensed.license) else {
            throw EngineFailure(message: "The AGPL is not shown before a download, or the MIT license is")
        }
        try expect(await words(LicenseSheet(model: licensed, license: license)), shows: [licensed.name, license.about, license.read, "Download"],
                   "The license of a model before its download")

        let other = Store(engine)
        other.dismissLanguageModelOffer()
        precondition(other.languageModelOffer == nil && other.missingLanguageModel != nil)

        // One made for dictation edits in the built-in modes, and leaves this one waiting.
        let editor = ModelSpec(id: "openwhispr-text-edit-sample", kind: .llm, name: "Dictation Editor",
                               source: model.source, sizeBytes: 529_000_000, license: "MIT", languages: ["en"])
        engine.install(editor)
        store.reload()
        let alone = store.languageModels
        guard let another = alone.needed, another != needed, alone.about != none.about else {
            throw EngineFailure(message: "A model made for dictation passes for one that follows instructions, or for none")
        }
        try expect(await words(ModelsPage()), shows: [alone.about, download, "Test the model", "Best for most people"],
                   "Models with a model made for dictation alone")
        try expect(await words(ModesPage()), shows: [another], "Modes with a model made for dictation alone")
        try expect(await words(ModeEditor(mode: custom)), shows: [another, download], hides: [keepsText],
                   "Mode editor with a model made for dictation alone")
        try expect(await words(HistoryPage()), shows: [CoreCopy.languageModelOffer, download],
                   "History with a model made for dictation alone")
        try expect(await words(StorageManager()), shows: [editor.name, "529 MB · English · MIT"], "Manage storage")

        engine.install(model)
        store.reload()
        precondition(store.languageModelOffer == nil && store.languageModel?.id == model.id, "The model made for dictation comes first")
        try expect(await words(ModelsPage()), shows: ["Delete \(model.name)"], hides: ["Delete \(store.activeModel?.name ?? "")"],
                   "A downloaded model, and the speech model in use")
        store.useLanguageModel(editor)
        precondition(store.languageModelOffer == nil && store.languageModel?.id == editor.id && store.languageModels.needed == nil,
                     "With both installed, the chosen one edits and the other follows instructions")
        store.useLanguageModel(model)
        try expect(await words(HistoryPage()), hides: [CoreCopy.languageModelOffer], "History with the model")
        try expect(await words(ModelsPage()), shows: [store.languageModels.about, "\(model.name) is in use", "Test the model"],
                   hides: [none.about, alone.about, download], "Models with the language model")
        try expect(await words(ModeEditor(mode: custom)), shows: [keepsText], "Mode editor with the model")

        guard let openai = ProviderPreset.services.first(where: { $0.id == "openai" }) else { throw EngineFailure(message: "No OpenAI preset") }
        try expect(await words(ServiceSheet(preset: openai, saved: nil)), shows: ["API key", "Connect", "Advanced"],
                   hides: ["Test connection", "Disconnect", "Model"], "A service before it is connected")
        store.perform { try $0.createProvider(ProviderConfig(id: openai.id, name: openai.rawValue,
            kind: .openAiCompatible(baseUrl: openai.endpoint, model: openai.defaultModel, key: "sample"))) }
        store.perform { try $0.updateMode({ var mode = custom; mode.polish = .llm(openai.id); return mode }()) }
        try expect(await words(ModelsPage()), shows: [modelsServicesAbout(connected: true), "Manage OpenAI", "Rewrites \(custom.name)."],
                   "Models with a connected service")
        try expect(await words(ServiceSheet(preset: openai, saved: store.service(openai))),
                   shows: ["Fix my slips", "Connection settings"], hides: ["Test connection", "Save", "API key"], "A connected service")
        try await clickControl("Connection settings")
        try expect(visibleWords(), shows: ["API key", "Test connection", "Disconnect", "Model"], hides: ["Save"], "Service settings")

        // ChatGPT connects in the browser. Only the user's switch may enable correction.
        try expect(await words(ModelsPage()), shows: [CoreCopy.chatgptAbout, "Set up ChatGPT…"], hides: ["Manage ChatGPT"],
                   "Models before a ChatGPT sign-in")
        let plan = ProviderConfig(id: .chatgpt, name: "ChatGPT", kind: .chatGpt(model: "gpt-6-luna", key: "sample"))
        let states: [(FfiChatGptState, limit: Bool, shows: [String], hides: [String])] = [
            (.signedOut, false, [CoreCopy.chatgptSignedOut, CoreCopy.chatgptContinue, CoreCopy.fixSlipsWritten], ["API key", "Disconnect"]),
            (.waitingForBrowser, false, [CoreCopy.chatgptWaiting, "Cancel"], [CoreCopy.chatgptContinue]),
            (.connected(planUse: false), false, [CoreCopy.chatgptPlanOff, CoreCopy.chatgptAllowPlan, "Connection settings"], ["Fix my slips"]),
            (.signInAgain, false, [CoreCopy.chatgptSignInAgain, "Connection settings"], ["Fix my slips"]),
            (.connected(planUse: true), true, [CoreCopy.chatgptLimit, CoreCopy.chatgptManageUsage], ["Fixes your slips"]),
            (.connected(planUse: true), false, [CoreCopy.serviceConnected, "Fix my slips", "Off", "Done", "Connection settings",
                                                "ChatGPT gets your text only when you seem to correct yourself", "about a second",
                                                "Never audio or text from password fields", "plan’s limits"],
             ["API key", CoreCopy.chatgptContinue, "Save", "Test connection", "Disconnect", "gpt-6-luna"])
        ]
        for (state, limit, shown, hidden) in states {
            let known = state != .signedOut && state != .waitingForBrowser
            engine.chatgpt = ChatGptStatus(state: state, email: known ? "person@example.com" : nil, knowsAccount: known,
                                           limitReached: limit, problem: nil)
            engine.deleteProvider(plan.id)
            if known { engine.createProvider(plan) }
            store.reload()
            await store.readChatgpt()
            try expect(await words(ChatGptSheet()), shows: shown, hides: hidden, "ChatGPT, \(state)")
        }
        // Simulate the browser returning while the same sheet remains open.
        engine.deleteProvider(plan.id)
        engine.chatgpt = ChatGptStatus(state: .waitingForBrowser, email: nil, knowsAccount: false, limitReached: false, problem: nil)
        await store.readChatgpt()
        try expect(await words(ChatGptSheet()), shows: [CoreCopy.chatgptWaiting], "Browser open")
        engine.createProvider(plan)
        engine.chatgpt = ChatGptStatus(state: .connected(planUse: true), email: "person@example.com", knowsAccount: true,
                                       limitReached: false, problem: nil)
        try await Task.sleep(for: .milliseconds(750))
        try expect(visibleWords(), shows: ["Fix my slips", "Off"], hides: ["Save"], "Browser returned")
        precondition(engine.settings.record.fixSlips == nil, "Signing in enabled corrections without permission")
        try await clickControl("fix_slips")
        precondition(engine.settings.record.fixSlips == "chatgpt", "Fix my slips did not select ChatGPT")
        try expect(visibleWords(), shows: ["\nOn\n", "Done"], hides: ["Save", "Off"], "Fix my slips on")
        try expect(await words(ModelsPage()), shows: ["Manage ChatGPT", "Fixes your slips when you correct yourself."],
                   hides: [CoreCopy.chatgptContinue], "Models with ChatGPT in use")
        try expect(await words(FixSlipsRow()), shows: ["ChatGPT", "Fix my slips"], "General with ChatGPT in use")
        try expect(await words(ChatGptSheet()), shows: ["Fix my slips", "\nOn\n"], "Reopened ChatGPT")
        try await clickControl("fix_slips")
        precondition(engine.settings.record.fixSlips == nil, "Fix my slips did not turn off")
        try expect(visibleWords(), shows: ["Off"], "Fix my slips off")
        try await clickControl("Connection settings")
        try expect(visibleWords(), shows: ["gpt-6-luna", "Test connection", "Disconnect", CoreCopy.chatgptOtherAccount, CoreCopy.chatgptManageUsage],
                   hides: ["Save"], "ChatGPT settings")
        print("PASS ChatGPT needs consent and the switch sets and clears fix_slips")
        engine.deleteProvider(plan.id)
        store.reload()

        engine.entries[0].rewrite = "Word rules only: no language model for this mode"
        store.reload()
        try expect(await words(HistoryPage()), hides: ["Word rules only"], "A History row before What you said")
        try expect(await words(HistoryPage(raw: true)), shows: ["Word rules only: no language model for this mode"], "A History row with its raw words")
        print("PASS the app says when Professional has no language model, offers it, and stops once it is there")

        // Buddy, from nothing to a service that answers, without leaving its page.
        engine.deleteProvider(openai.id)
        store.reload()
        engine.chatgpt = ChatGptStatus(state: .signedOut, email: nil, knowsAccount: false, limitReached: false, problem: nil)
        store.update { ($0.helper.talk, $0.helper.answers) = (false, nil) }
        await store.readChatgpt()
        try expect(await words(BuddyPage()), shows: ["Turn on Buddy", CoreCopy.answersConnect], "Buddy before it is on")
        try await clickControl("Turn on Buddy")
        precondition(store.settings.helper.talk, "Turn on Buddy left it off")
        try expect(visibleWords(), shows: ["choose who answers", CoreCopy.answersOther], hides: ["Turn on Buddy"], "Buddy without a service")
        try expect(await words(ChatGptSheet(answers: true)), shows: [answersConsent(service: plan.record, search: nil), CoreCopy.chatgptContinue],
                   hides: ["Fix my slips"], "ChatGPT, asked to answer")
        precondition(store.settings.helper.answers == nil, "ChatGPT answers before anybody signed in")
        engine.chatgpt.state = .waitingForBrowser
        await store.readChatgpt()
        try await Task.sleep(for: .milliseconds(250))
        engine.createProvider(plan)
        engine.chatgpt.state = .connected(planUse: true)
        try await Task.sleep(for: .milliseconds(750))
        try expect(visibleWords(), shows: [CoreCopy.answersOn], hides: ["Fix my slips"], "ChatGPT, connected to answer")
        precondition(store.settings.helper.answers == .chatgpt && store.settings.fixSlips == nil, "Connecting ChatGPT to answer did something else")
        store.update { $0.helper.answers = nil }
        let test = ProviderConfig(id: "test", name: "Test", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))
        engine.createProvider(test)
        try expect(await words(TalkGroup(picked: "test"), of: Store(engine)), shows: [answersUse(service: "Test"), answersConsent(service: test.record, search: nil), "It cannot search the web."],
                   hides: [answersConsent(service: plan.record, search: nil)], "Buddy with another service picked")
        engine.deleteProvider("test")
        try expect(await words(BuddyPage()), shows: [answersUse(service: "ChatGPT"), answersConsent(service: plan.record, search: nil)], "Buddy beside a connected service")
        try await clickControl("helper.answers")
        precondition(store.settings.helper.answers == .chatgpt, "One click did not choose the connected service")
        engine.helper.connections = HelperSample(nil).desk.connections(around: FfiConnectionsAround(support: .ready, calendar: nil, reminders: nil, grok: false, grokAnswers: false, grokBot: false))
        try expect(await words(BuddyPage(), of: Store(engine)), shows: [connectionsMissing(names: ["Claude Code", "Codex", "Grok Bot"])],
                   hides: ["Codex is not on this Mac."], "Programs that are not installed")
        engine.helper = HelperState()

        // The key of the web search: what is sent stands beside the field, and the key is never shown again.
        try expect(await words(SearchSheet(), of: Store(engine)), shows: [CoreCopy.searchKeyAbout, CoreCopy.searchGetKey, "API key", "Connect"],
                   hides: ["Test connection", "Disconnect"], "The web search before it is connected")
        try await clickControl("Connect")
        try expect(visibleWords(), shows: [CoreCopy.serviceNeedsKey], hides: ["Test connection"], "The web search without a key")
        engine.connectSearch(key: "made-up")
        engine.searchVerdict = .badKey(detail: "No such key.")
        try expect(await words(SearchSheet(), of: Store(engine)), shows: ["Test connection", "Disconnect", "Done"], hides: ["Save"], "The connected web search")
        try await clickControl("Test connection")
        try expect(visibleWords(), shows: [CoreCopy.serviceBadKey, "No such key."], "The test of a wrong key")
        precondition(engine.helperRequests.contains { if case .searchKey(.refused) = $0 { true } else { false } }, "The row did not hear of a wrong key")
        store.reload()
        try expect(await words(BuddyPage(), of: Store(engine)), shows: [answersConsent(service: plan.record, search: "parallel")],
                   hides: [answersConsent(service: plan.record, search: nil)], "Buddy with a web search")
        engine.disconnectSearch()
        // A server with tools: only one that answers is connected, and only with what Buddy can use.
        let look = engine.toolLook
        engine.toolLook = FfiToolLook(trouble: "It wants a key. Enter the one that its maker gave you.", tools: [])
        let toolStore = Store(engine)
        try expect(await words(ToolsGroup { _ in }, of: toolStore), shows: ["No tools yet", "Add a tool…"], "Buddy without tools")
        try expect(await words(ToolSheet(id: nil, reach: "npx flights"), of: toolStore), shows: ["with your rights"], "A tool that is a program")
        try expect(await words(ToolSheet(id: nil, reach: "https://flights.example.com/mcp"), of: toolStore), shows: ["API key", "Connect"], hides: ["with your rights"], "A new tool")
        try await clickControl("Connect")
        try expect(visibleWords(), shows: ["It wants a key."], "A tool without its key")
        precondition(engine.tools.isEmpty, "A tool that did not answer was connected")
        engine.toolLook = look
        try await clickControl("Connect")
        try expect(visibleWords(), shows: ["Search flights", "Book flight", "Books a seat. " + CoreCopy.toolAsks, "Remove…", "Done"], hides: ["API key"], "A connected tool")
        precondition(engine.tools.first?.allowed == ["search_flights", "compare_days", "book_flight"], "A new tool may do \(engine.tools)")
        try await clickControl("helper.tools.compare_days")
        precondition(engine.tools.first?.allowed == ["search_flights", "book_flight"], "The switch of one tool did nothing")
        try expect(await words(ToolsGroup { _ in }, of: toolStore), shows: ["flights.example.com", "Search flights", "Another one"], "Buddy with a tool")
        try await clickControl("helper.tools.flights.example.com")
        precondition(engine.tools.first?.isOn == false, "The switch of a server did nothing")
        engine.tools = []
        // The place he remembers for the weather is on the page, and one click forgets it.
        (engine.settings.helper.talk, engine.settings.helper.weatherPlace) = (true, "Lisbon")
        try expect(await words(BuddyPage(), of: Store(engine)), shows: ["What Buddy can show", "Weather in Lisbon", "Forget"], "Buddy with a place for the weather")
        // On the page it is below the edge of the window.
        try expect(await words(ShownGroup(), of: Store(engine)), shows: ["Weather in Lisbon"], "What Buddy shows")
        try await clickControl("Forget")
        precondition(engine.helperRequests.contains { if case .forgetPlace = $0 { true } else { false } }, "The place was not forgotten")
        engine.settings.helper.weatherPlace = nil
        try expect(await words(BuddyPage(), of: Store(engine)), shows: ["What Buddy can show"], hides: ["Weather in Lisbon"], "Buddy without one")
        store.reload()
        print("PASS Buddy is set up on its own page, and says what a service gets before it is chosen")

        // Setup goes on when the switch in System Settings changes, and a No to macOS opens nothing.
        engine.permissions = [.microphone: .granted, .accessibility: .denied]
        // The engine tells the newest store what it reads.
        let fresh = Store(engine)
        try expect(await words(Setup(step: .access, finish: {}), of: fresh), shows: ["Let Onset type for you", "Only copy my words instead"], "Setup without Accessibility")
        engine.permissions[.accessibility] = .granted
        try await Task.sleep(for: .milliseconds(1500))
        try expect(visibleWords(), shows: ["Choose a speech model"], hides: ["Let Onset type for you"], "Setup after Accessibility was allowed")
        engine.permissions[.microphone] = nil
        engine.refuses = true
        fresh.refreshPermissions()
        await fresh.request(.microphone)
        precondition(engine.openedSettings.isEmpty, "A No to macOS opened System Settings")
        await fresh.request(.microphone)
        precondition(engine.openedSettings == [.microphone], "The button after a No opened nothing")
        print("PASS Setup sees a permission by itself, and a No to macOS is left alone")
    }

    /// A click on a mode picks it for every app and one on Auto lets the app choose again. The two buttons of
    /// a mode are there for VoiceOver without the pointer. The apps of Auto fold away while it is not picked.
    private static func checkModes() async throws {
        let store = Store(MockEngineClient())
        let panel = NSPanel(contentRect: CGRect(origin: .zero, size: CGSize(width: LayoutSize.window.width, height: 1200)),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        let page = NSHostingView(rootView: ModesPage().onset(store))
        panel.contentView = page
        panel.orderFrontRegardless()
        defer { panel.orderOut(nil) }
        await Task.detached {
            var windows: CFTypeRef?
            _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
        }.value
        try await Task.sleep(for: .milliseconds(250))
        func button(_ name: String) throws -> CGRect {
            guard let node = elements(page).first(where: {
                $0.value(forKey: "accessibilityRole") as? String == "AXButton" && $0.value(forKey: "accessibilityLabel") as? String == name
            }), let frame = node.value(forKey: "accessibilityFrame") as? CGRect, !frame.isEmpty else {
                throw EngineFailure(message: "Modes has no button " + name)
            }
            return frame
        }
        func has(_ text: String) -> Bool {
            elements(page).contains { node in
                ["accessibilityLabel", "accessibilityValue"].contains { (node.value(forKey: $0) as? String)?.contains(text) == true }
            }
        }
        let apps = "Terminals", others = CoreCopy.autoOtherApps
        for name in ["Prompt", "Clean", "Auto"] {
            if name != "Auto" { _ = try (button("Try " + name), button("Edit " + name)) }
            let frame = try button(name)
            click(panel.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY)), in: panel)
            try await Task.sleep(for: .milliseconds(250))
            guard store.pickedName == name else { throw EngineFailure(message: "A click on \(name) left \(store.pickedName)") }
            // The apps show with Auto, and are one click away and said to be out of use without it.
            let used = name == "Auto"
            guard has(apps) == used, has(others) == used, has(autoAppsNotInUse(mode: name)) != used, has(CoreCopy.autoAppsShow) != used
            else { throw EngineFailure(message: "The apps of Auto do not fit \(name)") }
            if !used {
                let show = try button(CoreCopy.autoAppsShow)
                click(panel.convertPoint(fromScreen: CGPoint(x: show.midX, y: show.midY)), in: panel)
                try await Task.sleep(for: .milliseconds(250))
                guard has(apps), has(others) else { throw EngineFailure(message: "Show apps showed none") }
                let hide = try button(CoreCopy.autoAppsHide)
                click(panel.convertPoint(fromScreen: CGPoint(x: hide.midX, y: hide.midY)), in: panel)
                try await Task.sleep(for: .milliseconds(250))
            }
        }

        // The mode for all other apps can change on any pick, and changes no pick.
        store.pick(.mode(id: "casual"))
        store.update { $0.otherApps = "professional" }
        precondition(store.pickedName == "Casual" && store.settings.mode == "casual")
        store.pick(.auto)
        precondition(store.settings.otherApps == "professional" && store.settings.mode == "professional")
        store.update { $0.otherApps = "clean" }
        precondition(store.pickedName == "Auto")

        func rule() -> StyleRule { store.settings.appStyles.rules.first { $0.builtIn }! }
        let style = rule().style
        store.ruleStyle(rule()).wrappedValue = nil
        precondition(!rule().enabled && rule().style == style && store.ruleStyle(rule()).wrappedValue == nil,
                     "Same as other apps did not turn the rule off")
        store.ruleStyle(rule()).wrappedValue = .casual
        precondition(rule().enabled && rule().style == .casual, "A style did not turn the rule on again")
        print("PASS a click picks a mode or Auto, and an app can get the mode of all other apps")
    }

    /// Casual picked and a dictation into a mail app gives Casual. Auto gives Professional there, and says so
    /// before, in the bar, in History and in the confirmation. The core chooses; only the words are made up.
    private static func checkPickCounts() async throws {
        let engine = MockEngineClient()
        engine.front = AppContext(bundleId: "com.apple.mail", appName: "Mail")
        let store = Store(engine)
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let receive = engine.observer
        engine.observer = { event in receive?(event); pill.receive(event) }
        store.lookAtAppInFront()
        try await Task.sleep(for: .milliseconds(50))
        let picks: [(ModePick, line: String, mode: String, confirmation: String, origin: String?)] = [
            (.mode(id: "casual"), "Casual in every app", "Casual", "Added to Mail", nil),
            (.auto, "Professional in Mail", "Professional", "Professional · Added to Mail", "Auto picked Professional for Mail")
        ]
        for (pick, line, mode, confirmation, origin) in picks {
            store.pick(pick)
            precondition(store.modeInUse == line, store.modeInUse)
            try engine.beginDictation(.hold)
            precondition(pill.state == .listening(.hold, mode), "The bar says \(String(describing: pill.state))")
            engine.endDictation()
            for _ in 0..<40 where store.lastEntry == nil || engine.status != .ready { try await Task.sleep(for: .milliseconds(50)) }
            guard let entry = store.history.first, store.modeName(entry.mode) == mode, store.styleOrigin(entry) == origin else {
                throw EngineFailure(message: "\(line): History says \(store.history.first.map { store.modeName($0.mode) } ?? "nothing")")
            }
            precondition(pill.state?.message == confirmation, pill.state?.message ?? "no confirmation")
            try await Task.sleep(for: .milliseconds(DesignTokens.DurationMs.confirmation + 300))
        }
        print("PASS Casual counts in a mail app once picked, and Auto gives Professional there")
    }

    private static func checkHistory() async throws {
        let engine = MockEngineClient()
        let start = UInt64(Date().timeIntervalSince1970 * 1000)
        engine.entries = (0..<450).map { i in
            HistoryEntry(createdAt: start - UInt64(i) * 60_000, rawText: "note \(i)", finalText: "Note \(i).",
                         mode: "clean", model: "cohere-transcribe-2.0-nano", app: AppContext(appName: "Notes"), audioMs: 1000)
        }
        let store = Store(engine)
        precondition(store.history.count == Store.historyPage && store.hasOlderHistory)

        engine.historyRequests.removeAll()
        store.showOlderHistory()
        precondition(store.history.map(\.id) == engine.entries.prefix(2 * Store.historyPage).map(\.id))
        precondition(engine.historyRequests.allSatisfy { ($0.limit ?? .max) <= Store.historyPage + 1 },
                     "Showing older dictations fetched again the ones already shown: \(engine.historyRequests.map(\.limit))")

        // The oldest row shown is open. A dictation is saved meanwhile.
        let opened = store.history[store.history.count - 1].id
        let saved = HistoryEntry(createdAt: start + 60_000, rawText: "new", finalText: "New.", mode: "clean",
                                 model: "cohere-transcribe-2.0-nano", app: AppContext(appName: "Notes"), audioMs: 1000)
        engine.entries.insert(saved, at: 0)
        engine.observer?(.dictationSaved(saved))
        precondition(store.history.first?.id == saved.id)
        precondition(store.history.contains { $0.id == opened }, "A new dictation pushed the open row out")

        // A search hit older than every row the list shows is deleted.
        store.search("Note 42")
        guard let hit = store.searchResults.first(where: { $0.finalText == "Note 425." }) else {
            preconditionFailure("The search did not find Note 425")
        }
        precondition(!store.history.contains { $0.id == hit.id })
        store.deleteHistory(hit.id)
        precondition(!store.searchResults.contains { $0.id == hit.id }, "A deleted search hit stayed on screen")
        precondition(!engine.entries.contains { $0.id == hit.id })
        store.search("")

        // Another process deletes the last row shown, then older dictations are asked for.
        engine.entries.removeAll { $0.id == store.history.last?.id }
        let before = store.history.count
        store.showOlderHistory()
        precondition(store.history.count == min(before + Store.historyPage, engine.entries.count),
                     "Older dictations did not appear after the last row shown was deleted elsewhere")
        precondition(store.history.map(\.id) == engine.entries.prefix(store.history.count).map(\.id))
        print("PASS History pages from where it ends, keeps shown rows when a dictation is saved, and drops a deleted search hit")
        store.search("note")
        precondition(store.searchResults.count == Store.historyPage && store.searchHasOlder)
        store.showOlderSearchResults()
        precondition(store.searchResults.count == 2 * Store.historyPage)
        store.perform { try $0.clearHistory() }
        precondition(store.history.isEmpty && store.searchResults.isEmpty && !store.searchHasOlder && !store.hasOlderHistory)

        var secret = saved
        secret.rawText = "hunter two is my password"
        secret.finalText = "Hunter2 is my password."
        secret.status = .notPasted(.secureField)
        // Released over a password field, pasted where focus moved, and cancelled over one.
        var moved = secret
        moved.status = .delivered
        moved.sensitive = true
        var cancelledSecret = secret
        cancelledSecret.status = .cancelled
        cancelledSecret.sensitive = true
        var failedSecret = moved
        failedSecret.status = .notPasted(.deliveryFailed)
        for entry in [secret, moved, cancelledSecret, failedSecret] {
            precondition(!HistoryPage.Disclosure.newest.shows(entry, newest: entry.id))
            precondition(HistoryPage.Disclosure.open(entry.id).shows(entry, newest: entry.id))
            precondition(!HistoryPage.Disclosure.closed.shows(entry, newest: entry.id))
            for shown in [entry.recentText, entry.recentHelp, entry.recentAccessibilityLabel(time: "9:41")] {
                precondition(!shown.localizedCaseInsensitiveContains("hunter"),
                             "The menu shows words of a dictation that met a password field")
            }
        }
        var cancelled = saved
        cancelled.status = .cancelled
        precondition(HistoryPage.Disclosure.newest.shows(cancelled, newest: cancelled.id))
        precondition(cancelled.recentText == "New.")
        precondition(cancelledSecret.recentAccessibilityLabel(time: "9:41").contains("Canceled"))
        precondition(cancelled.recentHelp.hasPrefix("Canceled") && cancelled.recentAccessibilityLabel(time: "9:41").hasPrefix("Canceled"))
        var refused = saved
        refused.status = .notPasted(.deliveryFailed)
        precondition(refused.recentHelp.hasPrefix("Not pasted") && refused.recentAccessibilityLabel(time: "9:41").hasPrefix("Not pasted"))
        print("PASS the menu hides words kept from a password field and labels cancelled and unpasted dictations")

        // Pictures of both, with the password-field dictation newest, for a person to look at.
        let shown = MockEngineClient()
        secret.id = HistoryId()
        secret.createdAt = UInt64(Date().timeIntervalSince1970 * 1000)
        shown.entries.insert(secret, at: 0)
        shown.entries[1].status = .cancelled
        let pictures = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appending(path: ".build/Checks")
        try FileManager.default.createDirectory(at: pictures, withIntermediateDirectories: true)
        let pictured = Store(shown)
        try await checkCopy(pictured)
        try SnapshotRenderer.write(to: pictures, name: "history-password-field", size: CGSize(width: 1040, height: 760),
                                   scheme: .light) { HistoryPage().onset(pictured) }
        try SnapshotRenderer.write(to: pictures, name: "menu-password-field", size: CGSize(width: 376, height: 520),
                                   scheme: .light) { MenuPopover(open: { _ in }, setup: {}, demo: {}).onset(pictured) }
        print("PASS pictures in", pictures.path)
    }

    private static func checkCopy(_ store: Store) async throws {
        guard deliveryBoard.name != .general else { throw EngineFailure(message: "History checks need a private pasteboard") }
        let panel = NSPanel(contentRect: CGRect(origin: .zero, size: LayoutSize.window),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        let host = NSHostingView(rootView: HistoryPage().onset(store))
        panel.contentView = host
        panel.orderFrontRegardless()
        defer { panel.orderOut(nil) }
        await Task.detached {
            var windows: CFTypeRef?
            _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
        }.value
        try await Task.sleep(for: .milliseconds(250))

        for entry in store.history.prefix(2) {
            let nodes = elements(host)
            let labels = nodes.compactMap { $0.value(forKey: "accessibilityLabel") as? String }
            precondition(!labels.contains { $0.localizedCaseInsensitiveContains("hunter") })
            let action = entry.keptFromPasswordField ? "Copy sensitive dictation" : "Copy dictation"
            let label = "\(action) from \(entry.date.formatted())"
            guard let button = nodes.first(where: { $0.value(forKey: "accessibilityLabel") as? String == label }),
                  let frame = button.value(forKey: "accessibilityFrame") as? CGRect, !frame.isEmpty else {
                throw EngineFailure(message: "Missing \(label) among \(labels)")
            }
            let center = panel.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY))
            click(center, in: panel)
            try await Task.sleep(for: .milliseconds(100))
            precondition(deliveryBoard.string(forType: .string) == entry.finalText)
            // Only words kept from a password field are marked as a secret for clipboard managers.
            let concealed = deliveryBoard.types?.contains(NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")) == true
            precondition(concealed == entry.keptFromPasswordField)
            precondition(elements(host).contains { $0.value(forKey: "accessibilityLabel") as? String == "Copied from \(entry.date.formatted())" })
        }
        print("PASS one-click copy and feedback on closed sensitive and cancelled History rows")
    }

    private static let sentence = "Could you send the revised proposal to the design team before our meeting tomorrow morning?"

    private static func checkBarChanges() async throws {
        let pill = RecordingPill(engine: MockEngineClient(), chooseModel: {})
        pill.receive(.statusChanged(.recording(.hold)))
        let window = NSApp.windows.first { $0.isVisible && $0.contentView is PillView }!
        let view = window.contentView as! PillView
        let wide = window.frame
        let menu = ScreenLayout(window.screen!).usable.insetBy(dx: 430, dy: 0)
        let button = view.subviews[0]
        let event = NSEvent.mouseEvent(with: .leftMouseDown, location: .zero, modifierFlags: [],
            timestamp: 0, windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!
        button.mouseEntered(with: event)
        button.mouseDown(with: event)
        pill.receive(.partialText(sentence))
        button.mouseExited(with: event)
        button.mouseUp(with: event)
        try await Task.sleep(for: .milliseconds(240))
        let shown = view.displayed.layers.last!.face
        precondition(shown.hover == nil && shown.press == nil, "Cancel stayed highlighted after the bar grew")
        pill.receive(.partialText("Shorter"))
        pill.menuFrame = menu
        try await Task.sleep(for: .milliseconds(240))
        precondition(view.displayed.height == 64, "opening the popup collapsed the bar")
        pill.menuFrame = nil
        try await Task.sleep(for: .milliseconds(240))
        precondition(view.displayed.height == 64 && view.displayed.width == wide.width, "closing the popup collapsed the bar")
        pill.menuFrame = menu
        pill.receive(.statusChanged(.ready))
        try await Task.sleep(for: .milliseconds(200))
        precondition(!window.isVisible)
        for popup in [nil, menu] {
            pill.menuFrame = popup
            let prepared = window.frame.size
            pill.receive(.statusChanged(.recording(.hold)))
            precondition(window.frame.size == prepared, "first press resized the panel")
            if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                let whole = PillView.Face(state: pill.state!)
                precondition(view.displayed.width == whole.width && whole.width == StripLayout.compact.height && view.displayed.alpha < 1,
                             "the bar did not open as a small badge")
            }
            pill.receive(.statusChanged(.ready))
            pill.menuFrame = popup == nil ? menu : nil
            try await Task.sleep(for: .milliseconds(200))
            let expected = ScreenLayout(window.screen ?? NSScreen.screens[0]).recordingFrame(avoiding: pill.menuFrame)
            precondition(!window.isVisible && window.frame.size == expected.size, "popup change during the fade left the wrong size")
        }
        print("PASS pointer release during growth, popup size and first press with popup open or closed")
    }

    /// The bar around the notch: beside it while nobody speaks, below it for words and messages.
    private static func checkNotch() async throws {
        let notch = CGSize(width: 220, height: 38)
        let hold = PillState.listening(.hold, "Clean")
        func face(_ state: PillState, _ words: String = "", after: PillView.Face? = nil) -> PillView.Face {
            PillView.Face(state: state, words: words, notch: notch, previous: after)
        }
        let quiet = face(hold), words = face(hold, sentence)
        precondition(quiet.width == 336 && quiet.height == 38 && words.width == 336 && words.height == 94)
        precondition(words.visibleLines.count == 2 && words.visibleLines.allSatisfy { PillView.measure($0, PillView.wordsFont) <= 298 })
        precondition(face(hold, "Could").height == 72 && face(hold, "Could", after: words).height == 94, "a correction closed a line")
        precondition(face(hold, "Could", after: face(.error("No"))).height == 72)
        for state in [PillState.inserted(.app("Notes")), .noModel, .permission(.microphone), .notPasted(.deliveryFailed),
                      .notPasted(.secureField, blockedBy: "1Password"), .hint("Right Command", "Clean", .hold),
                      .error("Microphone disconnected. Choose another input in Settings.")] {
            let shown = face(state)
            let bar = CGRect(x: 0, y: 0, width: shown.width, height: shown.height)
            let controls = shown.controls(in: bar)
            let room = (controls.first?.frame.minX ?? bar.maxX) - 19
            precondition((1...2).contains(shown.message.count) && shown.message.allSatisfy { PillView.measure($0) <= room })
            precondition(shown.width <= 544 && controls.allSatisfy { bar.contains($0.frame) && $0.frame.maxY <= bar.maxY - 38 })
        }

        ScreenLayout.pretendNotch = notch
        defer { ScreenLayout.pretendNotch = nil }
        let engine = MockEngineClient()
        let pill = RecordingPill(engine: engine, chooseModel: {})
        engine.observer = { pill.receive($0) }
        try engine.beginDictation(.hold)
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }), let screen = window.screen,
              let view = window.contentView as? PillView else { throw EngineFailure(message: "Missing bar") }
        let top = CGRect(x: screen.frame.midX - 176, y: screen.frame.maxY - 94, width: 352, height: 94)
        precondition(window.frame == top && window.level > .statusBar && !window.hasShadow && !window.canBecomeKey,
                     "the bar is not around the notch: \(window.frame), level \(window.level.rawValue)")
        if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            precondition(view.displayed.width == 220 && view.displayed.height == 38, "the bar did not come out of the notch")
        }
        pill.receive(.partialText(sentence))
        try await Task.sleep(for: .milliseconds(240))
        precondition(window.frame == top && view.displayed.height == 94 && view.displayed.width == 336)
        // An open popup takes the room below the notch: the bar goes beside it and comes back.
        let menu = ScreenLayout(screen).usable.insetBy(dx: 430, dy: 0)
        pill.menuFrame = menu
        precondition(view.notch == nil && !window.frame.intersects(menu) && window.hasShadow && window.level == .floating)
        pill.menuFrame = nil
        precondition(window.frame == top && view.accessibilityValue() as? String == sentence)
        try press("Stop")
        precondition(engine.status == .transcribing, "Stop did nothing while the shortcut was held")
        try await Task.sleep(for: .milliseconds(900))
        precondition(pill.state == .inserted(.app("Notes")) && window.frame == top)
        pill.receive(.error("Microphone disconnected. Choose another input in Settings."))
        try press("Dismiss")
        try await Task.sleep(for: .milliseconds(200))
        precondition(!window.isVisible)
        print("PASS the bar around the notch: size, words, messages, Stop, popup and closing")
    }

    /// News of T3 Code in the bar: around the notch and below the menu bar, never in the way of a
    /// dictation, and answered with a click that takes no focus.
    private static func checkAlerts() async throws {
        defer { ScreenLayout.pretendNotch = nil }
        for notch in [nil, CGSize(width: 220, height: 38)] as [CGSize?] {
            ScreenLayout.pretendNotch = notch
            let engine = MockEngineClient(), sample = HelperSample()
            let pill = RecordingPill(engine: engine, chooseModel: {})
            engine.observer = { pill.receive($0) }
            var asked: [PillView.Action] = []
            pill.onAlertAction = { asked.append($0) }
            // As the agent does.
            pill.onBusyChange = { pill.tell(sample.view(free: !pill.busy).alert) }
            sample.news("waiting", 0)
            pill.tell(sample.view().alert)
            try await Task.sleep(for: .milliseconds(300))
            guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }), let screen = window.screen,
                  let view = window.contentView as? PillView else { throw EngineFailure(message: "Missing alert") }
            let (title, line) = HelperSample.threads[0]
            guard view.accessibilityLabel() == "\(title) \(CoreCopy.helperWaits). \(line)", !window.canBecomeKey, NSApp.keyWindow !== window else {
                throw EngineFailure(message: "The bar says \(view.accessibilityLabel() ?? "nothing")")
            }
            precondition(view.bounds.width >= view.displayed.width && view.bounds.height >= view.displayed.height
                         && view.displayed.height > 100 && view.subviews.allSatisfy { view.bounds.contains($0.frame) },
                         "the alert does not fit its panel: \(view.displayed.height) in \(view.bounds)")
            precondition(screen.frame.contains(window.frame) || notch != nil)
            try press(CoreCopy.helperLater)
            try press(CoreCopy.helperOpen)
            precondition(asked == [.later, .step(.open(id: "t3_code:mini:0"))], "the buttons asked for \(asked)")

            // A dictation takes its place at once, and it comes back when the bar is free.
            try engine.beginDictation(.hold)
            precondition(pill.state == .listening(.hold, "Clean"))
            sample.news("waiting", 1)
            pill.tell(sample.view(free: !pill.busy).alert)
            precondition(pill.state == .listening(.hold, "Clean"), "an alert covered a dictation")
            engine.cancelDictation()
            try await Task.sleep(for: .milliseconds(500))
            guard case .alert(let both) = pill.state, both.title == helperWaitingCount(count: 2), both.step == .show else {
                throw EngineFailure(message: "The alert did not come back with both threads: \(String(describing: pill.state))")
            }
            try press(CoreCopy.helperShow)
            precondition(asked.last == .step(.show))
            for thread in [0, 1] { sample.answered(thread) }
            pill.tell(sample.view().alert)
            try await Task.sleep(for: .milliseconds(300))
            precondition(pill.state == nil && !window.isVisible, "an answered thread stayed on the screen")

            // The next dictation finds the bar as it always was.
            let layout = ScreenLayout(screen)
            precondition(window.frame.size == layout.barFrame(avoiding: nil).size, "the alert left the panel at \(window.frame.size)")
            sample.news("finished", 2)
            pill.tell(sample.view().alert)
            precondition(view.accessibilityLabel() == HelperSample.threads[2].0 + " has finished")
            sample.now += UInt64(DesignTokens.DurationMs.helperNews)
            pill.tell(sample.view().alert)
            try await Task.sleep(for: .milliseconds(300))
            precondition(pill.state == nil && !window.isVisible, "news of a finished thread stayed")
        }
        for thread in HelperSample.threads.indices {
            for notch in [nil, CGSize(width: 220, height: 38)] as [CGSize?] {
                for state in ["waiting", "finished", "failed"] {
                    let sample = HelperSample()
                    sample.news(state, thread)
                    let face = PillView.Face(state: .alert(sample.view().alert!), notch: notch)
                    precondition(face.source?.name == SettingMeta.groupLabel("helper.waiting"))
                    let bar = CGRect(x: 0, y: 0, width: face.width, height: face.height)
                    precondition(face.width <= LayoutSize.strip.width && face.message.count <= 2
                                 && face.controls(in: bar).allSatisfy { bar.contains($0.frame) }, "\(state) \(thread) does not fit")
                }
            }
        }
        print("PASS alerts of T3 Code: notch and capsule, buttons without focus, giving way to a dictation, coming back, answered elsewhere")
    }

    /// What waits in the menu, the dot of the icon, and what a click asks.
    private static func checkWaitingThreads() async throws {
        let engine = MockEngineClient(), sample = HelperSample(), store = Store(engine)
        let screen = NSScreen.screens[0]
        let visible = ScreenLayout(screen).usable
        let popover = StatusPopover()
        popover.present(MenuPopover(open: { _ in }, setup: {}, demo: {}).onset(store),
                        for: CGRect(x: visible.midX - 16, y: visible.maxY + 4, width: 32, height: 22), on: screen)
        defer { popover.close() }
        guard let host = popover.contentViewController?.view, let window = host.window else { throw EngineFailure(message: "Menu did not open") }
        func rows() async throws -> [NSObject] {
            await Task.detached {
                var windows: CFTypeRef?
                _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
            }.value
            try await Task.sleep(for: .milliseconds(400))
            let all = elements(host)
            return HelperSample.threads.compactMap { title, _ in
                all.first { ($0.value(forKey: "accessibilityLabel") as? String)?.hasPrefix("\(title) \(CoreCopy.helperWaits)") == true }
            }
        }
        var count = try await rows().count
        guard count == 0 else { throw EngineFailure(message: "Rows without news") }
        for thread in 0..<5 { sample.news("waiting", thread) }
        engine.helper.view = sample.view()
        let shown = try await rows()
        guard shown.count == 3, let frame = shown[1].value(forKey: "accessibilityFrame") as? CGRect else {
            throw EngineFailure(message: "The menu shows \(shown.count) of 5 waiting threads")
        }
        click(window.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY)), in: window)
        try await Task.sleep(for: .milliseconds(100))
        guard case .open("t3_code:mini:1") = engine.helperRequests.last else { throw EngineFailure(message: "The row opened \(engine.helperRequests)") }
        for thread in 0..<4 { sample.answered(thread) }
        engine.helper.view = sample.view()
        count = try await rows().count
        guard count == 1 else { throw EngineFailure(message: "Answered threads stayed in the menu: \(count)") }

        // The sheet asks for the address in it, and forgets the sign-in when it is cancelled.
        let panel = NSPanel(contentRect: CGRect(x: 0, y: 0, width: 480, height: 400), styleMask: [.borderless, .nonactivatingPanel],
                            backing: .buffered, defer: false)
        let sheet = NSHostingView(rootView: HelperSheet(address: " \(HelperSample.server)/mcp ").onset(store))
        panel.contentView = sheet
        panel.orderFrontRegardless()
        defer { panel.orderOut(nil) }
        func clickButton(_ name: String) async throws {
            try await Task.sleep(for: .milliseconds(300))
            guard let frame = elements(sheet).first(where: { $0.value(forKey: "accessibilityLabel") as? String == name
                && $0.value(forKey: "accessibilityRole") as? String == NSAccessibility.Role.button.rawValue })?
                .value(forKey: "accessibilityFrame") as? CGRect else { throw EngineFailure(message: "The sheet has no " + name) }
            click(panel.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY)), in: panel)
            try await Task.sleep(for: .milliseconds(100))
        }
        try await clickButton("Connect")
        guard case .connect(HelperSample.server + "/mcp") = engine.helperRequests.last else { throw EngineFailure(message: "Connect asked \(engine.helperRequests)") }
        sample.connect()
        engine.helper.view = sample.view()
        try await clickButton("Cancel")
        guard case .stopConnecting = engine.helperRequests.last else { throw EngineFailure(message: "Cancel asked \(engine.helperRequests)") }

        let plain = Glyph.allCases[0].image(waiting: false), dotted = Glyph.allCases[0].image(waiting: true)
        precondition(dotted.isTemplate && dotted.size.width > plain.size.width && dotted.size.height == plain.size.height)
        print("PASS the menu lists what waits, three at most, opens a thread and lets go of answered ones, and the sheet connects")
    }

    /// The bar tells what was learned after the confirmation, and never in the place of a dictation.
    private static func checkLearned() async throws {
        let engine = MockEngineClient()
        let store = Store(engine)
        let pill = RecordingPill(engine: engine, chooseModel: {})
        var undone = 0
        pill.onUndo = { undone += 1 }
        let receive = engine.observer
        engine.observer = { event in
            receive?(event)
            pill.receive(event)
        }
        let front = NSApp.keyWindow
        func learn(_ term: String, _ heard: String) -> LearnedWord {
            let entry = VocabEntry(term: term, heardAs: [heard], source: .learned)
            engine.createWord(entry)
            let word = LearnedWord(entryId: entry.id.value, term: term, heard: heard, created: true)
            engine.observer?(.wordLearned(word))
            return word
        }
        let first = learn("Kaitlyn", "Katelyn")
        precondition(pill.state == .learned(first) && store.vocabulary.contains { $0.term == "Kaitlyn" })
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }) else {
            throw EngineFailure(message: "Missing bar")
        }
        precondition(window.contentView?.accessibilityLabel() == "Learned Kaitlyn")
        precondition(NSApp.keyWindow === front && !window.isKeyWindow, "the notice took the focus")
        let face = PillView.Face(state: .learned(first))
        precondition(face.height == StripLayout.compact.height && face.width <= StripLayout.compact.width)
        // A second one waits for the first, and a dictation goes before both.
        let second = learn("Priya", "Pria")
        precondition(pill.state == .learned(first))
        try press("Undo")
        precondition(undone == 1 && !engine.vocabulary.contains { $0.term == "Kaitlyn" })
        precondition(engine.vocabulary.contains { $0.term == "Priya" }, "Undo took more than it told")
        try await Task.sleep(for: .milliseconds(300))
        precondition(pill.state == .learned(second))
        try engine.beginDictation(.hold)
        precondition(pill.state == .listening(.hold, "Clean"))
        let third = learn("Marc", "Mark")
        precondition(pill.state == .listening(.hold, "Clean"), "the notice took the place of a dictation")
        try engine.endDictation()
        try await Task.sleep(for: .milliseconds(900))
        precondition(pill.state == .inserted(.app("Notes")))
        try await Task.sleep(for: .milliseconds(DesignTokens.DurationMs.confirmation + 300))
        precondition(pill.state == .learned(third))
        try press("Undo")
        try await Task.sleep(for: .milliseconds(300))
        precondition(pill.state == nil && !window.isVisible)
        print("PASS learned word, Undo, its place after a dictation and no focus")
    }

    private static func checkTranscript() {
        precondition(RecordingPill.preview("one\r\ntwo\rthree\nfour") == "one two three four")
        let hold = PillState.listening(.hold, "Clean")
        let quiet = PillView.Face(state: hold)
        // Until somebody speaks it is a round badge with the waveform, from the first frame on.
        precondition(quiet.width == 48 && quiet.height == 48 && quiet.visibleLines.isEmpty)
        let first = PillView.Frame.opening(quiet)
        precondition(first.width == 48 && first.height == 48 && first.alpha > 0)
        let free = PillView.Face(state: .listening(.handsFree, "Clean"))
        precondition(free.width < 144 && free.height == 48 && free.controls(in: CGRect(x: 0, y: 0, width: free.width, height: 48)).map(\.action) == [.cancel, .stop])
        // It grows into the words: one waveform all the way, and only the words fade in.
        let growing = PillView.Frame.settled(quiet).toward(.settled(.init(state: hold, words: "Could")), fraction: 0.25)
        precondition(growing.layers.count == 1 && growing.layers[0].weight == 1 && growing.width > 48 && growing.width < 352)
        precondition(growing.lineOpacity.allSatisfy { $0 < 1 })
        let short = PillView.Face(state: hold, words: "Could you send")
        let clause = PillView.Face(state: hold, words: "Could you send the revised proposal to the design team")
        precondition(short.width == 352 && short.height == 48)
        precondition(clause.width > short.width && clause.height == short.height)
        let full = PillView.Face(state: hold, words: sentence)
        for state in [hold, .listening(.handsFree, "Clean"), .working("Transcribing…")] {
            let face = PillView.Face(state: state, words: sentence)
            precondition(face.visibleLines.count == 2 && face.visibleLines.joined(separator: " ") == sentence)
            precondition(face.visibleLines.allSatisfy { PillView.measure($0, PillView.wordsFont) <= face.width - face.leading - face.trailing })
        }
        let revised = PillView.Face(state: hold, words: "Could you send it?", previous: full)
        precondition(revised.width == full.width && revised.height == full.height)
        precondition(revised.visibleLines == ["Could you send it?"])
        let mid = PillView.Frame.settled(clause).toward(.settled(full), fraction: 0.25)
        let reversed = mid.toward(.settled(revised), fraction: 0)
        precondition(mid.height > clause.height && mid.height < full.height && reversed.height == mid.height)
        let locked = PillState.listening(.handsFree, "Clean")
        let locking = PillView.Frame.settled(full).toward(.settled(.init(state: locked, words: sentence)), fraction: 30 / 190)
        let partial = locking.toward(.settled(.init(state: locked, words: sentence + " Yes")), fraction: 1 / 190)
        precondition(locking.layers.count == 1 && partial.layers.count == 1 && partial.layers[0].face.words == sentence + " Yes",
                     "the hands-free transition needs one transcript with the latest words")
        precondition(locking.controls > 0 && locking.controls < 1 && partial.controls < locking.controls + 0.02,
                     "a partial cut the hands-free fade short")
        let correction = PillView.Frame.settled(full).toward(.settled(.init(state: hold, words: sentence + " Yes")), fraction: 1 / 190)
        precondition(correction.lineOpacity.allSatisfy { $0 == 1 }, "a correction dimmed words already on screen")
        let long = sentence + " We need time to review the estimates and confirm the dates with everyone."
        let tail = PillView.Face(state: hold, words: long)
        precondition(tail.visibleLines.count == 2 && tail.visibleLines.last?.hasSuffix("everyone.") == true)
        // Compare both visible lines with one unbroken layout, including
        // corrections and withdrawals on either side of a block boundary.
        let take = (1...116).flatMap { "Point \($0) is that the team reviews item \($0) before we meet.".split(separator: " ") }
        precondition(take.joined(separator: " ").count > 3 * PillView.block)
        let font = PillView.wordsFont
        for state in [hold, locked] {
            var face: PillView.Face?
            func hear(_ said: String) {
                let words = RecordingPill.preview(said)
                let next = PillView.Face(state: state, words: words, previous: face)
                face = next
                let width = next.width - next.leading - next.trailing
                let styled = NSAttributedString(string: words, attributes: [.font: font])
                let path = CGPath(rect: CGRect(x: 0, y: 0, width: width, height: 20000), transform: nil)
                let frame = CTFramesetterCreateFrame(CTFramesetterCreateWithAttributedString(styled),
                                                     CFRange(location: 0, length: 0), path, nil)
                let lines = CTFrameGetLines(frame) as! [CTLine]
                let expected = lines.suffix(2).map { line in
                    let range = CTLineGetStringRange(line)
                    return (words as NSString).substring(with: NSRange(location: range.location, length: range.length))
                        .trimmingCharacters(in: .whitespaces)
                }
                precondition(next.visibleLines == expected, "wrong lines at \(styled.length) characters, width \(width)")
            }
            for count in 30...take.count {
                let said = take[..<count].joined(separator: " ")
                hear(said + "s")
                hear(said)
                if count % 7 == 0 {
                    hear(take[..<(count - 3)].joined(separator: " "))
                    hear(take[..<(count - 2)].joined(separator: " ") + "s")
                }
            }
            for sample in ["明日の会議で確認しましょう。", "请在明天开会之前确认这些日期。", "https://example.org/a-b/", "🪿👩🏾‍💻🤸🏼"] {
                let unbroken = String(repeating: sample, count: 7000 / sample.utf16.count)
                hear(unbroken)
                hear(unbroken + " Yes")
                hear(unbroken + " OK")
                hear(unbroken)
            }
            print("PASS unbroken transcript at", face!.width - face!.leading - face!.trailing, "points")
        }
    }

    private static func checkRecordingSounds() throws {
        var requests: [RecordingSounds.Cue] = []
        var clock = ContinuousClock.now
        var sounds = RecordingSounds(enabled: true, now: { clock }) { requests.append($0) }
        let level = EngineEvent.audioLevel(AudioLevel(rms: 0, peak: 0))
        func record() {
            sounds.receive(.statusChanged(.recording(.hold)))
            sounds.receive(level)
            sounds.receive(.statusChanged(.recording(.handsFree)))
            sounds.receive(level)
            clock += .seconds(2)
            sounds.receive(.statusChanged(.transcribing))
            sounds.receive(.statusChanged(.ready))
            clock += .seconds(2)
        }

        record()
        guard requests == [.start, .stop] else {
            throw EngineFailure(message: "Expected one start and one stop sound, got \(requests)")
        }
        requests.removeAll()
        sounds.enabled = false
        record()
        precondition(requests.isEmpty)
        sounds.enabled = true
        sounds.receive(.statusChanged(.recording(.hold)))
        sounds.receive(.error("Microphone unavailable"))
        sounds.receive(.statusChanged(.needsPermission(.microphone)))
        sounds.receive(level)
        precondition(requests.isEmpty)

        // A tap, then an attempt without sound, then a dictation: that one has its start sound.
        sounds.receive(.statusChanged(.recording(.hold)))
        sounds.receive(level)
        sounds.receive(.statusChanged(.ready))
        sounds.receive(.statusChanged(.recording(.hold)))
        sounds.receive(.statusChanged(.ready))
        requests.removeAll()
        sounds.receive(.statusChanged(.recording(.handsFree)))
        precondition(requests.isEmpty)
        sounds.receive(level)
        guard requests == [.start] else { throw EngineFailure(message: "No start sound after a tap and an attempt without audio") }
        clock += .seconds(2)
        sounds.receive(.statusChanged(.ready))
        precondition(requests == [.start, .stop])
        requests.removeAll()
        clock += .seconds(2)
        sounds.receive(.statusChanged(.recording(.hold)))
        sounds.receive(level)
        sounds.enabled = false
        clock += .seconds(2)
        sounds.receive(.statusChanged(.transcribing))
        precondition(requests == [.start])

        // Double-tap to lock: the first tap is a short hold, then hands-free starts.
        requests.removeAll()
        sounds.enabled = true
        clock += .seconds(2)
        sounds.receive(.statusChanged(.recording(.hold)))
        sounds.receive(level)
        clock += .milliseconds(150)
        sounds.receive(.statusChanged(.transcribing))
        sounds.receive(.statusChanged(.ready))
        clock += .milliseconds(150)
        sounds.receive(.statusChanged(.recording(.handsFree)))
        sounds.receive(level)
        clock += .seconds(3)
        sounds.receive(.statusChanged(.transcribing))
        guard requests == [.start, .stop] else {
            throw EngineFailure(message: "A double-tap should sound one start and one stop, got \(requests)")
        }
        print("PASS recording sounds follow first audio, stop, cancel, the switch, failed starts and a double-tap")
    }

    private static func checkUpdates() async throws {
        // 1. Channel choice and auto_check round-trip through the real Rust engine (schema 6).
        let home = FileManager.default.temporaryDirectory.appending(path: "onset-updates-check-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: home) }

        let handle1 = try InflectHandle(dataDir: home.path)
        var coreSettings = handle1.settings()
        precondition(coreSettings.updates.channel == .stable && coreSettings.updates.autoCheck,
                     "default updates should be stable and auto_check on")
        coreSettings.updates = FfiUpdateSettings(channel: .nightly, autoCheck: false)
        try handle1.updateSettings(settings: coreSettings)
        try handle1.shutdown()

        let handle2 = try InflectHandle(dataDir: home.path)
        let reloaded = handle2.settings().updates
        try handle2.shutdown()
        precondition(reloaded.channel == .nightly && !reloaded.autoCheck,
                     "updates settings did not round-trip through the engine")
        print("PASS updates channel and auto_check round-trip through the Rust engine")

        // 2. Settings > General > Updates rows exist and switch channels.
        let engine = MockEngineClient()
        engine.buildInfo = BuildInfo(version: "0.1.0-nightly.20261221", build: 202612211858,
                                     channel: .nightly, isDev: false)
        let store = Store(engine)
        store.tab = .general

        let panel = NSPanel(contentRect: CGRect(origin: .zero, size: CGSize(width: LayoutSize.window.width, height: 1600)),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        let page = NSHostingView(rootView: SettingsPage().onset(store))
        panel.contentView = page
        panel.orderFrontRegardless()
        defer { panel.orderOut(nil) }
        await Task.detached {
            var windows: CFTypeRef?
            _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
        }.value
        try await Task.sleep(for: .milliseconds(250))

        func textAndLabels(in root: NSObject) -> [String] {
            elements(root).flatMap { node -> [String] in
                let label = node.value(forKey: "accessibilityLabel") as? String
                let title = node.value(forKey: "accessibilityTitle") as? String
                let value = node.value(forKey: "accessibilityValue") as? String
                return [label, title, value].compactMap { $0 }
            }
        }

        let initialStrings = textAndLabels(in: page)
        for required in [
            "Updates",
            "Version 0.1.0-nightly.20261221 (Nightly · build 202612211858)",
            "Release channel",
            "Stable is tested. Nightly gets new features first and may have bugs.",
            "Check automatically",
            "Check now",
        ] {
            guard initialStrings.contains(required) else {
                throw EngineFailure(message: "Settings Updates row missing '\(required)'")
            }
        }
        store.updateChannelChoice.wrappedValue = .nightly
        precondition(engine.settings.updates.channel == .nightly, "Channel binding did not update engine settings")
        store.updateChannelChoice.wrappedValue = .stable
        precondition(engine.settings.updates.channel == .stable, "Channel binding did not switch back to stable")

        // 3. Faked core state `.ready` shows "Update ready" and "Restart to update" in Settings, and "Update" in the popover.
        var applyRequested = false
        engine.onApplyUpdate = { applyRequested = true }
        let staged = StagedUpdate(
            channel: .nightly,
            version: "0.2.0-nightly.20261221",
            build: 202612212230,
            commit: "0123456789abcdef0123456789abcdef01234567",
            notesUrl: "https://github.com/steven-3/onset/releases/tag/nightly",
            assetPath: "/tmp/Onset-0.2.0-nightly.20261221-mac-arm64.zip",
            size: 12_345,
            sha256: String(repeating: "a", count: 64)
        )
        engine.observer?(.updateStateChanged(.ready(staged)))
        try await Task.sleep(for: .milliseconds(250))

        let readySettingsStrings = textAndLabels(in: page)
        guard readySettingsStrings.contains("Update ready: 0.2.0-nightly.20261221"),
              readySettingsStrings.contains("Restart to update")
        else {
            throw EngineFailure(message: "Settings did not show Update ready and Restart to update")
        }

        let screen = NSScreen.screens[0]
        let visible = ScreenLayout(screen).usable
        let popover = StatusPopover()
        popover.present(MenuPopover(open: { _ in }, setup: {}, demo: {}).onset(store),
                        for: CGRect(x: visible.midX - 16, y: visible.maxY + 4, width: 32, height: 22), on: screen)
        try await Task.sleep(for: .milliseconds(300))
        defer { popover.close() }
        guard let popHost = popover.contentViewController?.view else {
            throw EngineFailure(message: "Popover did not open for Update ready check")
        }
        let popoverStrings = textAndLabels(in: popHost)
        guard popoverStrings.contains("Update ready"), popoverStrings.contains("0.2.0-nightly.20261221"),
              popoverStrings.contains("Update")
        else {
            throw EngineFailure(message: "Popover did not show Update ready, the version and Update: \(popoverStrings)")
        }
        store.restartToUpdate()
        precondition(applyRequested, "Restart to update did not invoke applyUpdate")
        print("PASS Settings Updates rows and Popover Update ready notice show and trigger restart")

        // With no window open, a failed action in the popover has nowhere else to say so.
        store.error = "The disk is full."
        try await Task.sleep(for: .milliseconds(150))
        let failed = textAndLabels(in: popHost)
        guard failed.contains("The disk is full."), failed.contains("Dismiss") else {
            throw EngineFailure(message: "The popover hides a failed action: \(failed)")
        }
        store.error = nil
        try await Task.sleep(for: .milliseconds(150))
        precondition(!textAndLabels(in: popHost).contains("The disk is full."))
        print("PASS the popover says why an action failed")

        let settingsWindow = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 300), styleMask: [.titled],
                                      backing: .buffered, defer: false)
        settingsWindow.isReleasedWhenClosed = false
        settingsWindow.contentView = NSHostingView(rootView: Color.clear.modifier(ErrorAlert()).onset(store))
        settingsWindow.orderFront(nil)
        try await Task.sleep(for: .milliseconds(150))
        precondition(settingsWindow.attachedSheet == nil)
        store.error = "The disk is full."
        try await Task.sleep(for: .milliseconds(600))
        guard let sheet = settingsWindow.attachedSheet else {
            throw EngineFailure(message: "A window hides a failed action")
        }
        settingsWindow.endSheet(sheet)
        store.error = nil
        settingsWindow.close()
        print("PASS a window says why an action failed")

        // Every other step says the same words in Settings and in the popover, and a failure names its step.
        let releases = releasesPageUrl()
        let steps: [(UpdateState, String, Bool)] = [
            (.waitingToCheck, "The check starts when your dictation ends.", false),
            (.checking, "Checking for updates…", false),
            (.downloading(version: "0.2.0"), "Downloading 0.2.0…", false),
            (.waitingToInstall(version: "0.2.0"), "0.2.0 installs when your dictation ends.", false),
            (.applying(version: "0.2.0"), "Installing 0.2.0…", false),
            (.failed(.check("offline"), releasesUrl: releases), "Could not check: offline", true),
            (.failed(.download("offline"), releasesUrl: releases), "Could not download the update: offline", true),
            (.failed(.install("disk full"), releasesUrl: releases), "Could not install the update: disk full", true),
            (.failed(.replaceByHand, releasesUrl: releases), updateLine(line: .replaceByHand), true)
        ]
        for (state, line, offersReleases) in steps {
            engine.observer?(.updateStateChanged(state))
            try await Task.sleep(for: .milliseconds(150))
            for (place, root) in [("Settings", page as NSObject), ("the popover", popHost)] {
                let strings = textAndLabels(in: root)
                guard strings.contains(line), strings.contains("Open Releases ↗") == offersReleases,
                      !strings.contains(where: { $0.hasPrefix("Could not check") && $0 != line }) else {
                    throw EngineFailure(message: "\(place) does not say '\(line)': \(strings.suffix(12))")
                }
            }
        }
        for state in [UpdateState.idle, .upToDate, .updated(version: "0.2.0")] {
            engine.observer?(.updateStateChanged(state))
            try await Task.sleep(for: .milliseconds(150))
            guard textAndLabels(in: page).contains(state.line), !textAndLabels(in: popHost).contains(state.line) else {
                throw EngineFailure(message: "'\(state.line)' belongs in Settings only")
            }
        }
        print("PASS Settings and the popover name every update step, and a failed install is not a failed check")

        try await checkUpdateAlert(store, engine, ready: staged)

        // 4. No update check starts during any active dictation phase; dev builds never auto-check.
        var activeStatus: EngineStatus = .recording(.hold)
        var logs: [FfiUpdateStep] = []
        var coordinatorStates: [UpdateState] = []
        let coordinator = UpdateCoordinator(
            buildInfo: BuildInfo(version: "0.1.0-nightly.20261221", build: 202612211858, channel: .nightly, isDev: false),
            currentStatus: { activeStatus },
            currentSettings: { FfiUpdateSettings(channel: .nightly, autoCheck: true) },
            checkFn: { _ in .upToDate },
            downloadFn: { _, _ in throw EngineFailure(message: "unexpected download") },
            initialDelay: .milliseconds(10),
            checkInterval: { _ in .seconds(60) },
            dictationRetryDelay: .milliseconds(20),
            onStateChange: { coordinatorStates.append($0) },
            onLog: { step, _, _ in logs.append(step) }
        )
        for busy in [EngineStatus.recording(.hold), .recording(.handsFree), .transcribing, .polishing, .delivering] {
            activeStatus = busy
            coordinator.checkNow()
            try await Task.sleep(for: .milliseconds(50))
            precondition(coordinator.checkCallCount == 0, "Manual check ran while dictation was active")
            precondition(coordinator.state == .waitingToCheck, "A click during a dictation looked like nothing happened")
        }
        activeStatus = .ready
        try await Task.sleep(for: .milliseconds(150))
        precondition(coordinator.checkCallCount == 1 && coordinatorStates == [.waitingToCheck, .checking, .upToDate],
                     "The waiting check did not run once dictation ended: \(coordinatorStates)")
        precondition(logs.contains(.waiting) && logs.suffix(2) == [.checking, .upToDate], "Unexpected log \(logs)")

        activeStatus = .recording(.hold)
        let autoTask = Task { await coordinator.runAutomaticCheckOnce() }
        try await Task.sleep(for: .milliseconds(70))
        precondition(coordinator.checkCallCount == 1, "Automatic check started while recording")
        activeStatus = .ready
        await autoTask.value
        precondition(coordinator.checkCallCount == 2, "Automatic check did not run once dictation became idle")

        // The menu opens and the Mac wakes up: a look right away, unless one was a moment ago or the
        // user turned automatic checks off.
        for automatic in [true, false] {
            let looker = UpdateCoordinator(
                buildInfo: BuildInfo(version: "0.1.0-nightly.20261221", build: 202612211858, channel: .nightly, isDev: false),
                currentStatus: { .ready },
                currentSettings: { FfiUpdateSettings(channel: .nightly, autoCheck: automatic) },
                checkFn: { _ in .upToDate },
                downloadFn: { _, _ in throw EngineFailure(message: "unexpected download") },
                initialDelay: .seconds(60),
                checkInterval: { _ in .seconds(60) },
                lookAgainAfter: .milliseconds(400),
                onStateChange: { _ in },
                onLog: { _, _, _ in }
            )
            looker.startScheduling(enabled: true)
            looker.lookNow()
            try await Task.sleep(for: .milliseconds(100))
            looker.lookNow()
            try await Task.sleep(for: .milliseconds(100))
            precondition(looker.checkCallCount == (automatic ? 1 : 0), "Opening the menu looked \(looker.checkCallCount) times")
            try await Task.sleep(for: .milliseconds(400))
            looker.lookNow()
            try await Task.sleep(for: .milliseconds(100))
            precondition(looker.checkCallCount == (automatic ? 2 : 0), "Opening the menu later did not look again")
            looker.stop()
        }
        print("PASS opening the menu or waking the Mac looks for an update, at most once a minute")

        let devCoordinator = UpdateCoordinator(
            buildInfo: BuildInfo(version: "0.1.0", build: 0, channel: .dev, isDev: true),
            currentStatus: { .ready },
            currentSettings: { FfiUpdateSettings(channel: .stable, autoCheck: true) },
            checkFn: { _ in .upToDate },
            downloadFn: { _, _ in throw EngineFailure(message: "unexpected download") },
            onStateChange: { _ in },
            onLog: { _, _, _ in }
        )
        await devCoordinator.runAutomaticCheckOnce()
        precondition(devCoordinator.checkCallCount == 0, "Dev build ran an automatic update check")
        print("PASS no update check starts during recording, transcribing, polishing, or delivering, and dev builds never auto-check")

        // 5. Concurrent manual "Check now" during an automatic check runs only one check/download (Item 7).
        nonisolated final class AtomicCounter: @unchecked Sendable {
            private let lock = NSLock()
            private var value = 0
            func increment() -> Int { lock.withLock { value += 1; return value } }
            func get() -> Int { lock.withLock { value } }
        }
        let downloadCalls = AtomicCounter()
        let fakeAvailable = FfiAvailableUpdate(
            channel: .nightly,
            version: "0.2.0-nightly.20261221",
            build: 202612212230,
            commit: "0123456789abcdef0123456789abcdef01234567",
            published: "2026-12-21T22:30:00Z",
            notesUrl: "https://github.com/steven-3/onset/releases/tag/nightly",
            assetUrl: "https://github.com/steven-3/onset/releases/download/nightly/Onset.zip",
            assetSize: 128,
            assetSha256: String(repeating: "b", count: 64),
            assetFilename: "Onset.zip"
        )
        let overlapRoot = home.appending(path: "overlap-updates", directoryHint: .isDirectory)
        var observedStates: [UpdateState] = []
        let singleFlightCoordinator = UpdateCoordinator(
            buildInfo: BuildInfo(version: "0.1.0-nightly.20261221", build: 202612211858, channel: .nightly, isDev: false),
            currentStatus: { .ready },
            currentSettings: { FfiUpdateSettings(channel: .nightly, autoCheck: true) },
            updatesRoot: { overlapRoot },
            checkFn: { _ in
                Thread.sleep(forTimeInterval: 0.15)
                return .available(update: fakeAvailable)
            },
            downloadFn: { update, stagingDir in
                _ = downloadCalls.increment()
                Thread.sleep(forTimeInterval: 0.15)
                return FfiStagedUpdate(
                    channel: update.channel,
                    version: update.version,
                    build: update.build,
                    commit: update.commit,
                    notesUrl: update.notesUrl,
                    assetPath: stagingDir + "/Onset.zip",
                    size: update.assetSize,
                    sha256: update.assetSha256
                )
            },
            onStateChange: { observedStates.append($0) },
            onLog: { _, _, _ in }
        )
        let overlapAuto = Task { await singleFlightCoordinator.runAutomaticCheckOnce() }
        try await Task.sleep(for: .milliseconds(30))
        // User clicks "Check now" twice while the silent automatic check is in flight.
        singleFlightCoordinator.checkNow()
        singleFlightCoordinator.checkNow()
        precondition(singleFlightCoordinator.state == .checking,
                     "Manual checkNow during an in-flight automatic check should promote state to .checking")
        await overlapAuto.value
        precondition(singleFlightCoordinator.checkCallCount == 1,
                     "Expected exactly 1 check call, got \(singleFlightCoordinator.checkCallCount)")
        precondition(downloadCalls.get() == 1,
                     "Expected exactly 1 download call, got \(downloadCalls.get())")
        guard case .ready(let overlapStaged) = singleFlightCoordinator.state,
              overlapStaged.version == fakeAvailable.version else {
            throw EngineFailure(message: "Single-flight check did not finish in .ready: \(singleFlightCoordinator.state)")
        }
        precondition(observedStates.contains(.checking))
        print("PASS automatic check + concurrent manual Check now runs exactly one check and one download")

        try await checkUpdateSchedule(home, fakeAvailable)
        try await checkAbandonedDownload(home, fakeAvailable)

        // An install asked for during a dictation says so and starts by itself afterwards. A copy that
        // refuses the signature says it has to be replaced, and does not offer the same update again.
        var speaking: EngineStatus = .recording(.hold)
        var installStates: [UpdateState] = []
        var installLogs: [(FfiUpdateStep, String?, String?)] = []
        let refusing = UpdateCoordinator(
            buildInfo: BuildInfo(version: "0.1.0-nightly.20261221", build: 202612211858, channel: .nightly, isDev: false),
            currentStatus: { speaking },
            currentSettings: { FfiUpdateSettings(channel: .nightly, autoCheck: true) },
            updatesRoot: { overlapRoot },
            checkFn: { _ in .available(update: fakeAvailable) },
            downloadFn: { update, _ in
                _ = downloadCalls.increment()
                return FfiStagedUpdate(channel: update.channel, version: update.version, build: update.build, commit: update.commit,
                                       notesUrl: update.notesUrl, assetPath: "", size: 0, sha256: "")
            },
            prepareFn: { _, _, _ in throw MacUpdateError.untrustedCodeSignature(-67050) },
            dictationRetryDelay: .milliseconds(20),
            onStateChange: { installStates.append($0) },
            onLog: { installLogs.append(($0, $1, $2)) }
        )
        speaking = .ready
        await refusing.performCheckAndStage(manual: true)
        guard case .ready = refusing.state else { throw EngineFailure(message: "Not ready: \(refusing.state)") }
        speaking = .recording(.hold)
        let install = Task { await refusing.applyReadyUpdate(stopIfNothingWaits: { true }) { _ in } }
        try await Task.sleep(for: .milliseconds(80))
        precondition(refusing.state == .waitingToInstall(version: fakeAvailable.version), "The install click was dropped")
        speaking = .ready
        let installed = await install.value
        precondition(!installed && refusing.state == .failed(.replaceByHand, releasesUrl: releasesPageUrl()), "\(refusing.state)")
        precondition(installStates.contains(.applying(version: fakeAvailable.version)), "The install never said it started")
        precondition(installLogs.map(\.0) == [.checking, .downloading, .ready, .waiting, .installing, .refused], "\(installLogs)")
        precondition(!installLogs.contains { ($0.2 ?? "").contains(NSHomeDirectory()) })
        let before = downloadCalls.get()
        await refusing.performCheckAndStage(manual: true)
        precondition(refusing.state == .failed(.replaceByHand, releasesUrl: releasesPageUrl()) && downloadCalls.get() == before,
                     "A copy that must be replaced downloaded the update again")
        print("PASS an install waits for the dictation, and a refused signature asks for a replacement by hand")
        try await checkInstallKeepsWords(home, fakeAvailable)

        // The first start of a new version is told apart once, by the copy it replaced.
        let updatedRoot = home.appending(path: "first-start", directoryHint: .isDirectory)
        func bundle(_ url: URL, version: String) throws {
            try FileManager.default.createDirectory(at: url.appending(path: "Contents"), withIntermediateDirectories: true)
            try PropertyListSerialization.data(fromPropertyList: ["CFBundleVersion": version], format: .xml, options: 0)
                .write(to: url.appending(path: "Contents/Info.plist"))
        }
        let running = updatedRoot.appending(path: "Onset.app", directoryHint: .isDirectory)
        try bundle(running, version: "2")
        precondition(!MacBundleApplier.firstStartAfterUpdate(updatesRoot: updatedRoot, runningBundle: running))
        try bundle(MacBundleApplier.rollbackBundleURL(updatesRoot: updatedRoot), version: "1")
        precondition(MacBundleApplier.firstStartAfterUpdate(updatesRoot: updatedRoot, runningBundle: running))
        precondition(!MacBundleApplier.firstStartAfterUpdate(updatesRoot: updatedRoot, runningBundle: running), "Told twice")
        print("PASS a new version is named once, at its first start")

        let fm = FileManager.default
        // An update that this macOS cannot start is refused, and says why.
        let newer = updatedRoot.appending(path: "Newer.app", directoryHint: .isDirectory)
        try fm.createDirectory(at: newer.appending(path: "Contents"), withIntermediateDirectories: true)
        try PropertyListSerialization.data(fromPropertyList: ["LSMinimumSystemVersion": "14.4"], format: .xml, options: 0)
            .write(to: newer.appending(path: "Contents/Info.plist"))
        for (major, minor, starts) in [(14, 0, false), (14, 3, false), (14, 4, true), (15, 0, true), (13, 9, false)] {
            let system = OperatingSystemVersion(majorVersion: major, minorVersion: minor, patchVersion: 0)
            do {
                try MacBundleApplier.checkSystem(for: newer, running: system)
                precondition(starts, "An update for 14.4 went onto \(major).\(minor)")
            } catch {
                precondition(!starts && error.localizedDescription == "The update needs macOS 14.4 or later.", "\(error)")
            }
        }
        print("PASS an update for a newer macOS is refused")

        // 6. Post-move verification catches a swapped unpacked bundle, restores rollback, and reports
        //    failed restores with the rollback path; unpackAndVerify catches tampered staged zips (Items 1, 8, 10).
        let swapDir = home.appending(path: "swap-test", directoryHint: .isDirectory)
        let installBundle = swapDir.appending(path: "Onset.app", directoryHint: .isDirectory)
        let swapRoot = swapDir.appending(path: "updates", directoryHint: .isDirectory)
        let unpackedCandidate = MacBundleApplier.unpackedDirectoryURL(updatesRoot: swapRoot)
            .appending(path: "Onset.app", directoryHint: .isDirectory)
        let decoyBundle = swapDir.appending(path: "Decoy.app", directoryHint: .isDirectory)
        let fakeZip = swapRoot.appending(path: "staging/fake.zip")

        try fm.createDirectory(at: installBundle, withIntermediateDirectories: true)
        try Data("original-v1".utf8).write(to: installBundle.appending(path: "marker"))
        try fm.createDirectory(at: decoyBundle, withIntermediateDirectories: true)
        try Data("tampered-decoy".utf8).write(to: decoyBundle.appending(path: "marker"))
        try fm.createDirectory(at: fakeZip.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("zip-bytes".utf8).write(to: fakeZip)

        // 6a. Tampered staged zip is rejected before unpack via Rust verify_staged (Item 10).
        let tamperedStaged = StagedUpdate(
            channel: .nightly,
            version: "0.2.0",
            build: 202612212230,
            commit: "0123456789abcdef0123456789abcdef01234567",
            notesUrl: "https://github.com/steven-3/onset/releases/tag/nightly",
            assetPath: fakeZip.path,
            size: 9,
            sha256: String(repeating: "0", count: 64)
        )
        do {
            _ = try MacBundleApplier.unpackAndVerify(staged: tamperedStaged, updatesRoot: swapRoot, targetBundle: installBundle)
            throw EngineFailure(message: "unpackAndVerify accepted a staged zip with wrong SHA-256")
        } catch let err as MacUpdateError {
            guard case .stagedVerificationFailed = err else {
                throw EngineFailure(message: "Expected stagedVerificationFailed, got \(err)")
            }
            precondition(!fm.fileExists(atPath: fakeZip.path), "Tampered staged zip was not deleted")
        }

        // 6b. Candidate swapped between pre-move check and move is caught after move and original restored (Item 1).
        try fm.createDirectory(at: unpackedCandidate, withIntermediateDirectories: true)
        try Data("valid-v2".utf8).write(to: unpackedCandidate.appending(path: "marker"))
        try Data("zip-bytes".utf8).write(to: fakeZip)
        do {
            _ = try MacBundleApplier.swapBundles(
                candidateApp: unpackedCandidate,
                targetBundle: installBundle,
                updatesRoot: swapRoot,
                stagedZipPath: fakeZip.path,
                beforeMoveToTarget: {
                    try? fm.removeItem(at: unpackedCandidate)
                    try? fm.copyItem(at: decoyBundle, to: unpackedCandidate)
                },
                verifyInstalledBundle: { bundle in
                    let marker = try String(contentsOf: bundle.appending(path: "marker"), encoding: .utf8)
                    guard marker == "valid-v2" else {
                        throw MacUpdateError.untrustedCodeSignature(-67050)
                    }
                }
            )
            throw EngineFailure(message: "swapBundles did not catch post-move tampered bundle")
        } catch let err as MacUpdateError {
            let desc = err.localizedDescription
            precondition(desc.contains("post-move verification") && desc.contains("The previous version was kept."),
                         "Unexpected post-move error: \(desc)")
        }
        let restoredMarker = try String(contentsOf: installBundle.appending(path: "marker"), encoding: .utf8)
        precondition(restoredMarker == "original-v1", "Original bundle was not restored after post-move failure")
        precondition(!fm.fileExists(atPath: fakeZip.path), "Staged zip should be deleted after post-move refusal")

        // 6c. Failed second move + failed restore reports the exact rollback path (Item 8).
        let missingCandidate = swapRoot.appending(path: "unpacked/Missing.app", directoryHint: .isDirectory)
        let rollbackURL = MacBundleApplier.rollbackBundleURL(updatesRoot: swapRoot)
        do {
            _ = try MacBundleApplier.swapBundles(
                candidateApp: missingCandidate,
                targetBundle: installBundle,
                updatesRoot: swapRoot,
                stagedZipPath: fakeZip.path,
                beforeMoveToTarget: {
                    // Simulate rollback becoming unavailable so restore also fails.
                    try? fm.removeItem(at: rollbackURL)
                }
            )
            throw EngineFailure(message: "swapBundles unexpectedly succeeded with missing candidate")
        } catch let err as MacUpdateError {
            let desc = err.localizedDescription
            precondition(!desc.contains("The previous version was kept."),
                         "Error falsely claimed previous version was kept: \(desc)")
            precondition(desc.contains(rollbackURL.path),
                         "Error did not report rollback path \(rollbackURL.path): \(desc)")
        }
        print("PASS unpackAndVerify catches tampered staged zips, swapBundles catches post-move swaps, and failed restores name rollback path")
    }

    /// The first check often comes before the network does. The next one must not wait for a day, and
    /// neither must the first one on a new channel.
    /// The pop-up of Check for Updates…: its words and buttons in every state, and what they do.
    private static func checkUpdateAlert(_ store: Store, _ engine: MockEngineClient, ready staged: StagedUpdate) async throws {
        let releases = releasesPageUrl()
        let (close, open) = (CoreCopy.updateClose, CoreCopy.updateOpenReleases)
        var closed = 0
        func expect(_ value: Bool, _ message: String) throws {
            guard value else { throw EngineFailure(message: "The update pop-up: " + message) }
        }
        func show() -> UpdateAlert { UpdateAlert(store) { closed += 1 } }
        func press(_ key: String, _ code: UInt16, in window: NSWindow) async throws {
            NSApp.postEvent(NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, characters: key, charactersIgnoringModifiers: key,
                isARepeat: false, keyCode: code)!, atStart: false)
            try await Task.sleep(for: .milliseconds(200))
        }
        func enter(_ state: UpdateState) { engine.observer?(.updateStateChanged(state)) }
        enter(.checking)
        let alert = show()
        let states: [(UpdateState, title: String, detail: String, buttons: [String], runs: Bool)] = [
            (.waitingToCheck, "Checking for updates…", "The check starts when your dictation ends.", [close], true),
            (.checking, "Checking for updates…", "", [close], true),
            (.upToDate, "Onset is up to date", "Version " + store.buildInfo.summary, [close], false),
            (.downloading(version: "0.2.0"), "Downloading 0.2.0…", CoreCopy.updateGoesOn, [close], true),
            (.ready(staged), "Update ready: " + staged.version, "Onset restarts to install it.", ["Restart to update", "Later"], false),
            (.waitingToInstall(version: "0.2.0"), "0.2.0 installs when your dictation ends.", "Onset restarts to install it.", [close], true),
            (.applying(version: "0.2.0"), "Installing 0.2.0…", "Onset restarts to install it.", [close], true),
            (.failed(.check("offline"), releasesUrl: releases), "Onset could not be updated", "Could not check: offline", [open, close], false),
            (.failed(.download("offline"), releasesUrl: releases), "Onset could not be updated",
             "Could not download the update: offline", [open, close], false),
            (.failed(.install("disk full"), releasesUrl: releases), "Onset could not be updated",
             "Could not install the update: disk full", [open, close], false),
            (.failed(.replaceByHand, releasesUrl: releases), "Onset could not be updated", updateLine(line: .replaceByHand), [open, close], false),
            (.failed(.reopen, releasesUrl: releases), updateLine(line: .reopen), "", [open, close], false),
            (.unsupportedSchema(schema: 9, releasesUrl: releases), "Onset could not be updated", updateLine(line: .newerFormat), [open, close], false)
        ]
        for (state, title, detail, buttons, runs) in states {
            enter(state)
            guard alert.title == title, alert.detail == detail, alert.buttons.map(\.title) == buttons, alert.runs == runs,
                  alert.window.isVisible, NSApp.modalWindow == nil else {
                throw EngineFailure(message: "The update pop-up is wrong for \(state): \(alert.title) | \(alert.detail) | \(alert.buttons.map(\.title))")
            }
        }
        try expect(closed == 0, "a step closed it")

        var installs = 0
        engine.onApplyUpdate = { installs += 1 }
        enter(.ready(staged))
        alert.buttons[1].performClick(nil)
        try expect(closed == 1 && installs == 0 && !alert.window.isVisible && store.updateState == .ready(staged),
                   "Later must close it and keep the update: closed \(closed), installs \(installs), \(store.updateState)")
        enter(.checking)
        try expect(!alert.window.isVisible, "a step after closing brought it back")

        enter(.ready(staged))
        let second = show()
        second.buttons[0].performClick(nil)
        try expect(installs == 1 && closed == 1 && second.window.isVisible,
                   "Restart must install and keep it: installs \(installs), closed \(closed)")
        for (key, code, installed) in [("\r", 36, 2), ("\u{1b}", 53, 2)] as [(String, UInt16, Int)] {
            try await press(key, code, in: second.window)
            try expect(installs == installed && second.window.isVisible == (code == 36),
                       "Return must restart and Escape close: key \(code), installs \(installs), closed \(closed)")
        }
        for (key, code) in [("\r", 36), ("\u{1b}", 53)] as [(String, UInt16)] {
            enter(.upToDate)
            let only = show(), before = closed
            try await press(key, code, in: only.window)
            try expect(closed == before + 1 && !only.window.isVisible, "key \(code) must close it when Close is the only button")
        }
        // Another channel was chosen, so there is nothing left to say.
        let last = show(), before = closed
        enter(.idle)
        try expect(closed == before + 1 && !last.window.isVisible, "it stays with nothing to say")
        print("PASS the update pop-up names every step, installs on a click and keeps the update when closed")
    }

    private static func checkUpdateSchedule(_ home: URL, _ update: FfiAvailableUpdate) async throws {
        var channel = UpdateChannel.stable
        var failures: [UInt32] = []
        nonisolated final class Feed: @unchecked Sendable {
            private let lock = NSLock()
            private var asked = [UpdateChannel]()
            func ask(_ channel: UpdateChannel) -> Int { lock.withLock { asked.append(channel); return asked.count } }
            var all: [UpdateChannel] { lock.withLock { asked } }
        }
        let feed = Feed()
        let coordinator = UpdateCoordinator(
            buildInfo: BuildInfo(version: "0.1.0", build: 1, channel: .stable, isDev: false),
            currentStatus: { .ready },
            currentSettings: { FfiUpdateSettings(channel: channel, autoCheck: true) },
            updatesRoot: { home.appending(path: "schedule", directoryHint: .isDirectory) },
            checkFn: { channel in
                if feed.ask(channel) <= 2 { throw EngineFailure(message: "offline") }
                return .upToDate
            },
            downloadFn: { _, _ in throw EngineFailure(message: "unexpected download") },
            initialDelay: .milliseconds(10),
            checkInterval: { _ in .seconds(60) },
            retryDelay: { failures.append($0); return .milliseconds(20) },
            onStateChange: { _ in },
            onLog: { _, _, _ in }
        )
        defer { coordinator.stop() }
        coordinator.startScheduling(enabled: true)
        try await Task.sleep(for: .milliseconds(400))
        precondition(feed.all == [.stable, .stable, .stable] && failures == [1, 2], "\(feed.all) \(failures)")
        precondition(coordinator.state == .upToDate)
        channel = .nightly
        coordinator.settingsChanged(FfiUpdateSettings(channel: .nightly, autoCheck: true), allowAutoSchedule: true)
        try await Task.sleep(for: .milliseconds(300))
        precondition(feed.all.dropFirst(3) == [.nightly], "\(feed.all)")
        precondition(updateCheckIntervalSecs(channel: .nightly) == 900 && updateCheckIntervalSecs(channel: .stable) == 86_400)
        precondition([1, 2, 3, 4, 9].map { updateRetryDelaySecs(failures: $0) } == [60, 300, 900, 900, 900])
        print("PASS a check without an answer is tried again soon, and a new channel is checked at once")
    }

    /// A download that ends clears the staging folder, so the one a new channel starts must wait for it.
    private static func checkAbandonedDownload(_ home: URL, _ update: FfiAvailableUpdate) async throws {
        nonisolated final class Downloads: @unchecked Sendable {
            private let lock = NSLock()
            private var steps = [String]()
            func add(_ step: String) { lock.withLock { steps.append(step) } }
            var all: [String] { lock.withLock { steps } }
        }
        let downloads = Downloads()
        var channel = UpdateChannel.nightly
        let coordinator = UpdateCoordinator(
            buildInfo: BuildInfo(version: "0.1.0", build: 1, channel: .nightly, isDev: false),
            currentStatus: { .ready },
            currentSettings: { FfiUpdateSettings(channel: channel, autoCheck: false) },
            updatesRoot: { home.appending(path: "abandoned", directoryHint: .isDirectory) },
            checkFn: { channel in
                var found = update
                found.channel = channel
                return .available(update: found)
            },
            downloadFn: { update, _ in
                downloads.add("start \(update.channel)")
                Thread.sleep(forTimeInterval: update.channel == .nightly ? 0.3 : 0.02)
                downloads.add("end \(update.channel)")
                return FfiStagedUpdate(channel: update.channel, version: update.version, build: update.build,
                                       commit: update.commit, notesUrl: update.notesUrl, assetPath: "", size: 0, sha256: "")
            },
            onStateChange: { _ in },
            onLog: { _, _, _ in }
        )
        coordinator.checkNow()
        for _ in 0..<50 where downloads.all.isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        channel = .stable
        coordinator.settingsChanged(FfiUpdateSettings(channel: .stable, autoCheck: false), allowAutoSchedule: true)
        await coordinator.performCheckAndStage(manual: true)
        precondition(downloads.all == ["start nightly", "end nightly", "start stable", "end stable"], "\(downloads.all)")
        guard case .ready(let staged) = coordinator.state, staged.channel == .stable else {
            throw EngineFailure(message: "The new channel's download is not ready: \(coordinator.state)")
        }
        print("PASS a download starts only after an abandoned one has ended")
    }

    /// A dictation can start after the last look at the status, and one that was cancelled does not
    /// show there. The engine has the last word before the app is moved aside.
    private static func checkInstallKeepsWords(_ home: URL, _ update: FfiAvailableUpdate) async throws {
        nonisolated final class Moves: @unchecked Sendable {
            private let lock = NSLock()
            private var value = [String]()
            func add(_ step: String) { lock.withLock { value.append(step) } }
            var all: [String] { lock.withLock { value } }
        }
        func install(refusals: Int, unsavedWait: Duration) async throws -> (steps: [String], states: [UpdateState]) {
            let root = home.appending(path: "words-\(refusals)", directoryHint: .isDirectory)
            let target = root.appending(path: "Installed/Onset.app", directoryHint: .isDirectory)
            let candidate = MacBundleApplier.unpackedDirectoryURL(updatesRoot: root)
                .appending(path: "Onset.app", directoryHint: .isDirectory)
            try FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
            let moves = Moves()
            var states: [UpdateState] = []
            let coordinator = UpdateCoordinator(
                buildInfo: BuildInfo(version: "0.1.0", build: 1, channel: .nightly, isDev: false),
                currentStatus: { .ready },
                currentSettings: { FfiUpdateSettings(channel: .nightly, autoCheck: true) },
                updatesRoot: { root },
                checkFn: { _ in .available(update: update) },
                downloadFn: { update, _ in
                    FfiStagedUpdate(channel: update.channel, version: update.version, build: update.build,
                                    commit: update.commit, notesUrl: update.notesUrl, assetPath: "", size: 0, sha256: "")
                },
                prepareFn: { _, _, _ in
                    moves.add("unpack")
                    try FileManager.default.createDirectory(at: candidate, withIntermediateDirectories: true)
                    return candidate
                },
                dictationRetryDelay: .milliseconds(20),
                unsavedWait: unsavedWait,
                onStateChange: { states.append($0) },
                onLog: { _, _, _ in }
            )
            await coordinator.performCheckAndStage(manual: true)
            var left = refusals
            // The unsigned folder is refused after the move, so nothing is ever started.
            let applied = await coordinator.applyReadyUpdate(
                targetBundle: target, beforeMoveToTarget: { moves.add("move") },
                stopIfNothingWaits: {
                    defer { left -= 1 }
                    moves.add(left > 0 ? "words wait" : "stop")
                    return left <= 0
                },
                terminateAndRelaunch: { _ in moves.add("relaunch") }
            )
            precondition(!applied && FileManager.default.fileExists(atPath: target.path))
            precondition(!FileManager.default.fileExists(atPath: candidate.path), "The unpacked update was left behind")
            return (moves.all, states)
        }
        let waited = try await install(refusals: 2, unsavedWait: .seconds(5))
        precondition(waited.steps == ["unpack", "words wait", "words wait", "stop", "move"], "\(waited.steps)")
        precondition(waited.states.contains(.waitingToInstall(version: update.version)), "\(waited.states)")
        let stuck = try await install(refusals: .max, unsavedWait: .milliseconds(100))
        precondition(stuck.steps.first == "unpack" && Set(stuck.steps.dropFirst()) == ["words wait"], "\(stuck.steps)")
        precondition(stuck.states.last == .failed(.install(CoreCopy.updateDictationUnsaved), releasesUrl: update.notesUrl),
                     "\(stuck.states)")
        print("PASS an update moves nothing while words wait, and gives up in plain words when they never land")
    }

    /// Keeps the pipes of the check below open: a window process that loses its agent exits.
    private static var agentPipes: [Pipe] = []

    /// A click that reaches the window process as it is about to start over is answered by the old one.
    private static func checkClickBeforeStartingOver() async throws {
        let requests = Pipe(), messages = Pipe()
        agentPipes = [requests, messages]
        fflush(stdout)
        let output = dup(STDOUT_FILENO)
        dup2(requests.fileHandleForWriting.fileDescriptor, STDOUT_FILENO)
        let connection = PanelConnection()
        dup2(output, STDOUT_FILENO)
        close(output)
        dup2(messages.fileHandleForReading.fileDescriptor, STDIN_FILENO)
        var opened = 0
        connection.listen { message in if case .openWindow = message { opened += 1 } }

        let writer = PipeWriter(messages.fileHandleForWriting)
        let reader = requests.fileHandleForReading
        nonisolated final class Lines: @unchecked Sendable {
            private var buffer = Data()
            func next(_ file: FileHandle) -> PanelRequest? {
                while true {
                    if let end = buffer.firstIndex(of: 10) {
                        defer { buffer = Data(buffer[(end + 1)...]) }
                        return try? JSONDecoder().decode(PanelRequest.self, from: buffer[..<end])
                    }
                    let data = file.availableData
                    if data.isEmpty { return nil }
                    buffer.append(data)
                }
            }
        }
        let lines = Lines()
        func answer(clickFirst: Bool) {
            DispatchQueue.global().async {
                guard let request = lines.next(reader), case .restarting = request.operation else { return }
                if clickFirst { writer.send(PanelMessage.openWindow) }
                writer.send(PanelMessage.result(request.id, Data("true".utf8)))
            }
        }
        answer(clickFirst: true)
        let lostClick = try connection.mayStartOver()
        precondition(!lostClick && opened == 0, "The window process started over with a click waiting")
        let released = await Task.detached { lines.next(reader) }.value
        guard case .ready = released?.operation else { throw EngineFailure(message: "The agent still holds its messages") }
        for _ in 0..<50 where opened == 0 { try await Task.sleep(for: .milliseconds(10)) }
        precondition(opened == 1, "The click was lost")
        answer(clickFirst: false)
        let idle = try connection.mayStartOver()
        precondition(idle, "The window process never starts over")
        print("PASS a click just before the window process starts over is answered")
    }

    /// The shortcut is off while the sheet that records one listens, and only then.
    /// What Settings, Models and History say when the engine sees it another way.
    private static func checkWhatSettingsSay() throws {
        func expect(_ value: Bool, _ message: String) throws { guard value else { throw EngineFailure(message: message) } }
        let engine = MockEngineClient()
        engine.settings.speechModel = nil
        engine.settings.micDevice = "unplugged"
        let store = Store(engine)
        try expect(store.activeModel?.recommended == true, "No model is in use while the engine takes the recommended one")
        try expect(store.currentMic == CoreCopy.micNotConnected, "Settings names \(store.currentMic) for a microphone that is gone")
        engine.failsToDelete = true
        let entry = store.history[0]
        store.deleteHistory(entry.id)
        try expect(store.history.contains { $0.id == entry.id } && store.error != nil, "A dictation that is still there left History")
        engine.failsToDelete = false
        store.deleteHistory(entry.id)
        try expect(!store.history.contains { $0.id == entry.id }, "A deleted dictation stayed in History")
        try expect(shortcutHint(shortcut: "F5", activation: .toggle) == "Press F5 to dictate", "Hold, for a key that is pressed")
        try expect(Settings().smartFormatting == Settings(try coreDefaults()).smartFormatting, "Other defaults than the engine's")
        print("PASS Settings, Models and History say what the engine does")
    }
    private static func coreDefaults() throws -> FfiSettings {
        let home = FileManager.default.temporaryDirectory.appending(path: "onset-defaults-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: home) }
        let handle = try InflectHandle(dataDir: home.path)
        defer { try? handle.shutdown() }
        return handle.settings()
    }

    private static func checkRecordingShortcut() {
        let engine = MockEngineClient(isDemo: false)
        let store = Store(engine)
        func on() -> Bool { !engine.paused }
        func post(_ name: Notification.Name) { NotificationCenter.default.post(name: name, object: NSApp) }
        store.setRecordingShortcut(true)
        precondition(!on(), "The shortcut worked while the sheet listened for keys")
        post(NSApplication.didResignActiveNotification)
        precondition(on(), "The shortcut stayed off in another app")
        post(NSApplication.didBecomeActiveNotification)
        precondition(!on(), "Back in the sheet, the shortcut was still on")
        store.setRecordingShortcut(false)
        post(NSApplication.didBecomeActiveNotification)
        precondition(on(), "The closed sheet turned the shortcut off")
        print("PASS a shortcut sheet left open does not turn dictation off in other apps")
    }

    private static func checkSettingsCoverage() async throws {
        let descriptors = settingDescriptors().filter { $0.platforms.contains(.macOs) }
        precondition(!descriptors.isEmpty, "settingDescriptors() returned no macOS settings")

        // Verify by-id FFI read/write round-trip on live engine settings.
        let home = FileManager.default.temporaryDirectory.appending(path: "onset-schema-check-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: home) }
        let handle = try InflectHandle(dataDir: home.path)
        defer { try? handle.shutdown() }
        let originalSounds = try handle.getSetting(id: "sounds")
        precondition(originalSounds == .bool(value: true))
        try handle.setSetting(id: "sounds", value: .bool(value: false))
        let updatedSounds = try handle.getSetting(id: "sounds")
        precondition(updatedSounds == .bool(value: false))

        let engine = MockEngineClient()
        // The switches for alerts are there once a machine is connected, and those for the calendar and
        // the reminders once they are on.
        engine.helper = HelperState(view: HelperSample().view())
        (engine.settings.helper.calendar, engine.settings.helper.reminders) = (true, true)
        let store = Store(engine)

        func collectIds(in root: NSObject) -> Set<String> {
            Set(elements(root).compactMap { $0.value(forKey: "accessibilityIdentifier") as? String }.filter { !$0.isEmpty })
        }

        // Mount every setting on its real page, including Buddy's connection and alert controls.
        let panel = NSPanel(contentRect: CGRect(origin: .zero, size: CGSize(width: LayoutSize.window.width, height: 2400)),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        let page = NSHostingView(rootView: Workspace().onset(store))
        panel.contentView = page
        panel.orderFrontRegardless()
        defer { panel.orderOut(nil) }

        var settingsIds = Set<String>()
        for (section, tab) in [(SectionName.settings, SettingsTab.general), (.buddy, .general), (.settings, .privacy)] {
            store.section = section
            store.tab = tab
            await Task.detached {
                var windows: CFTypeRef?
                _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
            }.value
            try await Task.sleep(for: .milliseconds(250))
            settingsIds.formUnion(collectIds(in: page))
        }

        // Auto is the switch of app styles, in the list of modes.
        let modes = NSHostingView(rootView: ModesPage().onset(store))
        panel.contentView = modes
        await Task.detached {
            var windows: CFTypeRef?
            _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
        }.value
        try await Task.sleep(for: .milliseconds(250))
        settingsIds.formUnion(collectIds(in: modes))

        // Mode and speech model selectors live in the menu bar popover (and their workspace pages).
        let screen = NSScreen.screens[0]
        let visible = ScreenLayout(screen).usable
        let popover = StatusPopover()
        popover.present(MenuPopover(open: { _ in }, setup: {}, demo: {}).onset(store),
                        for: CGRect(x: visible.midX - 16, y: visible.maxY + 4, width: 32, height: 22), on: screen)
        try await Task.sleep(for: .milliseconds(300))
        defer { popover.close() }
        guard let popHost = popover.contentViewController?.view else {
            throw EngineFailure(message: "Popover did not open for settings coverage check")
        }
        let popoverIds = collectIds(in: popHost)
        let popoverSettings: Set<String> = ["mode", "speech_model"]

        var missing: [String] = []
        for desc in descriptors {
            let found = popoverSettings.contains(desc.id)
                ? popoverIds.contains(desc.id)
                : settingsIds.contains(desc.id)
            if !found {
                missing.append("\(desc.id) (\(desc.groupLabel))")
            }
        }
        guard missing.isEmpty else {
            throw EngineFailure(message: "Described macOS settings missing a Mac control: \(missing.joined(separator: ", ")) (settingsIds=\(settingsIds.sorted()), popoverIds=\(popoverIds.sorted()))")
        }
        print("PASS every described macOS setting (\(descriptors.count)) has a control in the Mac UI")
    }

    /// No control may lie under the scroll bar, with bars that float and with bars that always show.
    private static func checkScrollBars() async throws {
        let engine = MockEngineClient()
        let store = Store(engine)
        let size = LayoutSize.compactWindow
        let window = NSPanel(contentRect: CGRect(origin: .zero, size: size),
                             styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        defer { window.orderOut(nil) }
        func scrollViews(_ view: NSView) -> [NSScrollView] {
            (view as? NSScrollView).map { [$0] } ?? view.subviews.flatMap(scrollViews)
        }
        let pages = SectionName.allCases.map { ($0, SettingsTab.general) } + [(.settings, .privacy), (.settings, .about)]
        let controls: Set<String> = ["AXButton", "AXCheckBox", "AXMenuButton", "AXPopUpButton", "AXRadioButton", "AXTextField", "AXSwitch"]
        var checked = 0
        for (section, tab) in pages {
            store.section = section
            store.tab = tab
            let host = NSHostingView(rootView: Workspace().onset(store))
            host.sizingOptions = []
            window.contentView = host
            window.setContentSize(size)
            window.orderFrontRegardless()
            await Task.detached {
                var windows: CFTypeRef?
                _ = AXUIElementCopyAttributeValue(AXUIElementCreateApplication(getpid()), kAXWindowsAttribute as CFString, &windows)
            }.value
            try await Task.sleep(for: .milliseconds(250))
            guard let scroll = scrollViews(host).first(where: { $0.hasVerticalScroller }), let bar = scroll.verticalScroller else {
                throw EngineFailure(message: "No scroll view on \(section.rawValue)")
            }
            guard bar.scrollerStyle == NSScroller.preferredScrollerStyle else { throw EngineFailure(message: "Unexpected scroll bar style") }
            let track = window.convertToScreen(bar.convert(bar.bounds, to: nil))
            let page = window.convertToScreen(host.convert(host.bounds, to: nil))
            guard track.maxX <= page.maxX else { throw EngineFailure(message: "The scroll bar leaves the window on \(section.rawValue)") }
            for node in elements(host) {
                guard let role = node.value(forKey: "accessibilityRole") as? String, controls.contains(role),
                      let frame = node.value(forKey: "accessibilityFrame") as? CGRect, !frame.isEmpty, frame.midY < track.maxY else { continue }
                // The bar's own track is made of buttons.
                if frame.minX >= track.minX && frame.maxX <= track.maxX { continue }
                checked += 1
                // Pages that fit have no bar, and must still end where their heading does.
                guard frame.maxX <= page.maxX - LayoutSize.pageMargin + 0.5 else {
                    throw EngineFailure(message: "'\(node.value(forKey: "accessibilityLabel") as? String ?? role)' sticks out past the page on \(section.rawValue)")
                }
                // Rows scrolled out of sight count too: they pass under the same track.
                guard frame.maxX <= track.minX || frame.minX >= track.maxX else {
                    throw EngineFailure(message: "The scroll bar covers '\(node.value(forKey: "accessibilityLabel") as? String ?? role)' on \(section.rawValue)")
                }
            }
        }
        print("PASS the scroll bar covers none of \(checked) controls on any page,",
              NSScroller.preferredScrollerStyle == .legacy ? "always shown" : "floating")
    }

    static func main() async throws {
        // Into a file, the lines before a crash would be lost with it.
        setvbuf(stdout, nil, _IOLBF, 0)
        if CommandLine.arguments.contains("--outside-probe") {
            NSApp.setActivationPolicy(.regular)
            NSApp.activate()
            try await Task.sleep(for: .seconds(5))
            return
        }
        if CommandLine.arguments.contains("--buddy-idle") { return try await checkBuddyIdle() }
        if CommandLine.arguments.contains("--own-field") { return try await checkWritingOnTheCard() }
        if CommandLine.arguments.contains("--buddy") { return try await checkTalk() }
        if CommandLine.arguments.contains("--daily") { return try await checkDaily() }
        if CommandLine.arguments.contains("--bar") {
            checkTranscript()
            try await checkBarChanges()
            try await checkNotch()
            try await checkAlerts()
            try await checkWaitingThreads()
            try await checkAgenda()
            try await checkAgendaSource()
            try await checkTalk()
            try await checkLearned()
            return
        }
        if CommandLine.arguments.contains("--access") { return try await AccessCheck.run() }
        try await checkScrollBars()
        if CommandLine.arguments.contains("--scroll-bars") { return }
        try checkRecordingSounds()
        try await checkUpdates()
        try await checkSettingsCoverage()
        checkRecordingShortcut()
        try await checkClickBeforeStartingOver()
        try await checkHistory()
        try await checkLanguageModel()
        try await checkModes()
        try await checkPickCounts()
        checkTranscript()
        for (code, flags, wanted) in [
            (0, [], nil), (53, .option, nil),
            (49, [.option, .capsLock], HotkeyBinding(modifiers: [.option], key: "Space")),
            (15, [.control, .shift], HotkeyBinding(modifiers: [.control, .shift], key: "R")),
            (96, .function, HotkeyBinding(modifiers: [], key: "F5")),
            (123, [.control, .function], HotkeyBinding(modifiers: [.control], key: "Left")),
            (18, [.control, .shift], HotkeyBinding(modifiers: [.control, .shift], key: "1"))
        ] as [(UInt16, NSEvent.ModifierFlags, HotkeyBinding?)] {
            let found = Shortcut.parse(code, flags: flags)
            guard found == wanted else { throw EngineFailure(message: "Key \(code) was recorded as \(String(describing: found))") }
        }
        try checkWhatSettingsSay()

        let engine = MockEngineClient()
        let store = Store(engine)
        try await checkMenu(store)
        try await checkMenuRows(store)
        try checkModeBar()
        try await checkBarChanges()
        try await checkNotch()
        try await checkAlerts()
        try await checkWaitingThreads()
        try await checkAgenda()
        try await checkAgendaSource()
        try await checkTalk()
        try await checkLearned()
        let pill = RecordingPill(engine: engine, chooseModel: {})
        let receive = engine.observer
        engine.observer = { event in
            receive?(event)
            pill.receive(event)
        }
        let count = store.history.count
        try engine.beginDictation(.hold)
        try await Task.sleep(for: .milliseconds(250))
        precondition(store.status == .recording(.hold) && store.level > 0)
        precondition(pill.state == .listening(.hold, "Clean"))
        // Auto picks another mode for the app: the bar never goes on naming the one it started in.
        pill.receive(.styleChosen(StyleChoice(appName: "Terminal", style: nil, modeId: "prompt")))
        precondition(pill.state == .listening(.hold, "Prompt"))
        pill.receive(.styleChosen(StyleChoice(appName: "Notes", style: nil, modeId: "clean")))
        precondition(pill.state == .listening(.hold, "Clean"))
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.contentView is PillView }),
              let screen = window.screen, let view = window.contentView else {
            throw EngineFailure(message: "Missing bar")
        }
        let layout = ScreenLayout(screen)
        precondition(layout.usable.contains(window.frame) && window.frame.maxY >= layout.usable.maxY - 10)
        let menu = CGRect(x: window.frame.midX - 180, y: layout.usable.maxY - 432, width: 376, height: 432)
        pill.menuFrame = menu
        precondition(!window.frame.intersects(menu))
        pill.menuFrame = nil
        precondition(window.frame == layout.recordingFrame(avoiding: nil))
        pill.receive(.partialText("Testing live words"))
        precondition(view.accessibilityValue() as? String == "Testing live words")
        let panelFrame = window.frame
        pill.receive(.partialText(sentence))
        precondition(view.accessibilityValue() as? String == sentence && window.frame == panelFrame)
        let wideMenu = layout.usable.insetBy(dx: 430, dy: 0)
        pill.menuFrame = wideMenu
        precondition(window.frame.width == 422 && view.bounds.width == 422 && !window.frame.intersects(wideMenu))
        precondition(view.subviews.allSatisfy { view.bounds.contains($0.frame) })
        pill.menuFrame = nil
        precondition(window.frame == panelFrame && view.accessibilityValue() as? String == sentence)
        let multi = String(repeating: sentence + "\n", count: 4)
        pill.receive(.partialText(multi))
        precondition(view.accessibilityValue() as? String == multi.replacingOccurrences(of: "\n", with: " "))
        try press("Cancel")
        pill.receive(.partialText("Late text"))
        precondition(view.accessibilityValue() == nil)
        try await Task.sleep(for: .milliseconds(100))
        precondition(store.status == .ready && pill.state == nil && store.history.count == count)
        try engine.beginDictation(.handsFree)
        try press("Cancel")
        precondition(engine.status == .ready && pill.state == nil)
        try engine.beginDictation(.handsFree)
        precondition(view.accessibilityValue() == nil)
        pill.receive(.partialText(sentence))
        precondition(view.subviews.count == 2 && view.subviews.allSatisfy { view.bounds.contains($0.frame) })
        try await Task.sleep(for: .milliseconds(230))
        precondition(view.subviews.map(\.frame.midY) == [32, 32])
        try press("Stop")
        precondition(store.status == .transcribing)
        try await Task.sleep(for: .milliseconds(900))
        precondition(store.status == .ready && store.history.count == count + 1)
        precondition(pill.state == .inserted(.app("Notes")))
        let confirmation = NSApp.windows.first { $0.isVisible && $0.contentView is PillView }
        precondition(confirmation?.contentView?.accessibilityLabel() == "Added to Notes")
        try engine.beginDictation(.hold)
        try await Task.sleep(for: .seconds(1.2))
        precondition(pill.state == .listening(.hold, "Clean"))
        precondition(view.accessibilityValue() as? String == "See you")
        print("PASS live words, cancellation, restart, top placement and popup avoidance", window.frame)
        engine.cancelDictation()

        engine.status = .delivering
        engine.observer?(.error("Paste unavailable"))
        engine.observer?(.dictationFinished(store.history[0]))
        engine.status = .needsPermission(.inputMonitoring)
        precondition(pill.state == .inserted(.clipboard))
        engine.status = .ready

        var entry = store.history[0]
        for reason in [NotPastedReason.deliveryFailed, .secureField] {
            entry.status = .notPasted(reason)
            pill.receive(.statusChanged(.delivering))
            pill.receive(.error("Paste unavailable"))
            pill.receive(.statusChanged(.ready))
            precondition(pill.state == .error("Paste unavailable"), "The bar promised a save before confirmation")
            pill.receive(.dictationSaved(entry))
            precondition(pill.state == .notPasted(reason))
            let saved = PillView.Face(state: .notPasted(reason))
            precondition(saved.width < 422 && saved.height == 48 && saved.label.contains("Saved in History"))
            precondition(view.accessibilityLabel() == saved.label && view.toolTip == saved.label)
            try press(CoreCopy.copy)
            precondition(deliveryBoard.string(forType: .string) == entry.finalText)
            let concealed = deliveryBoard.types?.contains(.init("org.nspasteboard.ConcealedType")) == true
            precondition(concealed == entry.keptFromPasswordField)
            precondition(pill.state == .inserted(.clipboard))
            pill.receive(.dictationSaved(entry))
            precondition(pill.state == .inserted(.clipboard), "A late save reopened the bar")
        }

        // Another app keeps typing private: the bar names it, and has the words even without History.
        entry.status = .notPasted(.secureField)
        entry.blockedBy = "1Password"
        for saved in [true, false] {
            deliveryBoard.clearContents()
            pill.receive(.statusChanged(.delivering))
            pill.receive(.error("1Password is blocking typing."))
            pill.receive(saved ? .dictationSaved(entry) : .dictationUnsaved(entry))
            pill.receive(.statusChanged(.ready))
            precondition(view.accessibilityLabel() == "1Password is blocking typing."
                         + (saved ? " Your words are in History." : ""))
            let face = PillView.Face(state: .notPasted(.secureField, blockedBy: "1Password", saved: saved))
            precondition(face.width <= LayoutSize.strip.width && face.height == 48)
            try press(CoreCopy.copy)
            precondition(deliveryBoard.string(forType: .string) == entry.finalText)
        }
        precondition(entry.undeliveredReason == "1Password was blocking typing")
        entry.blockedBy = nil
        print("PASS words that were not pasted are one click away, and the bar says who blocks typing")
        pill.receive(.statusChanged(.delivering))
        pill.receive(.error("Paste unavailable"))
        pill.receive(.statusChanged(.recording(.hold)))
        pill.receive(.dictationSaved(entry))
        entry.status = .cancelled
        pill.receive(.dictationSaved(entry))
        precondition(pill.state == .listening(.hold, "Clean"))
        pill.receive(.statusChanged(.ready))
        print("PASS the bar confirms only saved delivery failures and ignores late History writes")
        entry.status = .delivered
        for app in [nil, AppContext(appName: "  "), AppContext(appName: "Private", isSecureField: true)] {
            entry.app = app
            pill.receive(.dictationFinished(entry))
            precondition(pill.state == .inserted(.app(nil)))
            precondition(confirmation?.contentView?.accessibilityLabel() == "Text inserted")
        }

        entry.app = AppContext(appName: "T3 Code")
        entry.mode = "prompt"
        entry.style = AppliedStyle(style: .prompt, ruleId: "assistants", appChanged: false)
        pill.receive(.dictationFinished(entry))
        precondition(view.accessibilityLabel() == "Prompt · Added to T3 Code")
        if let state = pill.state {
            let pictures = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appending(path: ".build/Checks")
            try SnapshotRenderer.writePair(to: pictures, name: "prompt-confirmation", size: CGSize(width: 544, height: 96)) {
                ZStack { Onset.desktop; BarPicture(state).floating }
            }
        }
        entry.app = AppContext(appName: "Notes")
        entry.mode = "clean"
        entry.style = AppliedStyle(style: .prompt, ruleId: "assistants", appChanged: true)
        pill.receive(.dictationFinished(entry))
        precondition(view.accessibilityLabel() == "Added to Notes")
        print("PASS the confirmation names the app style only when it applied")

        let message = "Microphone disconnected. Choose another input in Settings."
        engine.observer?(.error(message))
        let failure = NSApp.windows.first { $0.isVisible && $0.contentView is PillView }
        precondition(failure?.frame == panelFrame)
        let error = PillView.Face(state: .error(message))
        precondition(error.width <= 544 && error.height == 48)
        precondition(failure?.contentView?.accessibilityLabel() == message)
        try press("Dismiss")
        precondition(pill.state == nil)
        engine.observer?(.error(message))
        try await Task.sleep(for: .milliseconds(DesignTokens.DurationMs.notice) - .milliseconds(500))
        precondition(pill.state == .error(message), "trouble left before it could be read")
        try await Task.sleep(for: .milliseconds(900))
        precondition(pill.state == nil && confirmation?.isVisible == false, "trouble stayed on the screen")
        print("PASS trouble leaves by itself")

        let model = store.catalog[1]
        try engine.download(model)
        try await Task.sleep(for: .milliseconds(260))
        precondition(store.progress[model.id] != nil)
        store.cancelDownload(model.id)
        try await Task.sleep(for: .milliseconds(250))
        precondition(store.progress[model.id] == nil && !store.installed.contains { $0.spec.id == model.id })
        print("PASS shortcut validation, bar actions, delivery destinations, fixed-height errors, interrupted dismissal and download cancellation")
    }
}
#endif
