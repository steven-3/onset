#if BEHAVIOR
import InflectCore
import SwiftUI

/// What Buddy shows. Every service, the calendar and the screen are made up: nothing goes to the network, and no app opens.
extension Behavior {
    /// One Buddy with made-up services behind him.
    @MainActor final class Shown {
        let engine = MockEngineClient()
        let sample = AgendaSample()
        let shots = ScreenshotSample()
        let pill: RecordingPill
        let agent: HelperAgent

        init() {
            engine.settings.helper.talk = true
            pill = RecordingPill(engine: engine, chooseModel: {})
            agent = HelperAgent(engine: engine, pill: pill, agenda: sample, shots: shots, apps: AppSample())
        }

        var card: HelperAlert? { if case .alert(let alert) = pill.state { alert } else { nil } }
        var view: PillView? { NSApp.windows.lazy.compactMap { $0.isVisible ? $0.contentView as? PillView : nil }.first }
        var spoken: String { view?.accessibilityValue() as? String ?? "" }
        var threads: ThreadExtras { ThreadExtras(agent.desk.threads(now: HelperAgent.now), beside: card) }

        func say(_ words: String, wait ms: Int = 500) async throws {
            agent.receive(.talk(words))
            try await Task.sleep(for: .milliseconds(ms))
            await view?.waitForCard()
        }
        func escape() async throws {
            agent.receive(.escape)
            try await Task.sleep(for: .milliseconds(300))
        }
        /// There is a part of the card for this, with a name, and a click on it asks for just that. The card stays as it is.
        func click(_ action: PillView.Action) throws {
            guard let button = view?.button(for: action) else { throw EngineFailure(message: "Nothing to click for \(action)") }
            guard let view, view.bounds.contains(button.frame), button.accessibilityLabel()?.isEmpty == false else { throw EngineFailure(message: "\(action) is not on the card") }
            var clicked: PillView.Action?
            let act = pill.onAlertAction
            defer { pill.onAlertAction = act }
            pill.onAlertAction = { clicked = $0 }
            precondition(button.accessibilityPerformPress())
            guard clicked == action else { throw EngineFailure(message: "A click asked for \(String(describing: clicked)) and not for \(action)") }
        }
    }

    static func checkShown() async throws {
        try await checkShownWeek()
        try await checkShownWeather()
        try await checkShownInChat()
        try await checkShownPictures()
        try await checkShownMap()
        try await checkShownShot()
        try await checkRecall()
        try await checkSpending()
        try await checkWidgets()
        try await checkMac()
        try await checkMusic()
    }

    private static func checkShownWeek() async throws {
        let buddy = Shown()
        defer { buddy.agent.stop() }
        let day = Calendar.current.startOfDay(for: .now).addingTimeInterval(36 * 3600)
        buddy.sample.items.events = [FfiAgendaEvent(id: "dentist", title: "Dentist", place: "", texts: [], start: day.ms, end: day.ms + 3_600_000, travelMs: 0, allDay: false, skipped: false)]
        buddy.sample.answers[.calendar] = .granted
        (buddy.engine.settings.helper.calendar, buddy.engine.settings.helper.evening) = (true, false)
        buddy.agent.settingsChanged()
        try await Task.sleep(for: .milliseconds(700))
        // Whatever weekday it is, the event is in one of the two weeks.
        for words in ["What’s on this week?", "What’s on next week?"] {
            try await buddy.say(words)
            // A week without anything is said in words.
            guard case .agenda(let agenda)? = buddy.threads.show else { continue }
            precondition(agenda.days.count > 0 && buddy.spoken.contains(agenda.days[0].label), buddy.spoken)
            guard let event = agenda.days.flatMap(\.events).first else { throw EngineFailure(message: "Days without the event") }
            precondition(event.title == "Dentist" && buddy.spoken.contains("Dentist"))
            try buddy.click(.step(.event(id: event.id)))
            // The same days beside each other, without a service, and a click still opens the event.
            try await buddy.say("Can you put it in a horizontal format?")
            guard case .agenda(let turned)? = buddy.threads.show else { throw EngineFailure(message: "No days after turning them") }
            precondition(turned.layout == (agenda.days.count > 1 ? .columns : .list) && turned.days.count == agenda.days.count && buddy.engine.questions.isEmpty)
            precondition(buddy.spoken.contains("Dentist"), buddy.spoken)
            try buddy.click(.step(.event(id: event.id)))
            try await buddy.escape()
            precondition(buddy.card == nil)
            print("PASS the week is shown as days, below or beside each other, and a click opens the event")
            return
        }
        throw EngineFailure(message: "The event is in neither week")
    }

    private static func checkShownWeather() async throws {
        let buddy = Shown()
        defer { buddy.agent.stop() }
        let engine = buddy.engine
        engine.found = { _ in .weather(.sample(now: HelperAgent.now)) }

        // Without a place he asks, and the place alone is enough then. It is kept for the next time.
        try await buddy.say("What’s the weather?")
        precondition(engine.looks.isEmpty && buddy.card?.title == "Where?", "\(String(describing: buddy.card))")
        try await buddy.say("Lisbon")
        precondition(engine.looks == [.weather(place: "Lisbon")] && engine.questions.isEmpty, "\(engine.looks)")
        guard case .weather(let weather)? = buddy.threads.show else { throw EngineFailure(message: "No weather") }
        precondition(buddy.card?.title == "Lisbon, Portugal" && !weather.hours.isEmpty && buddy.spoken.contains(weather.days[1].label), buddy.spoken)
        precondition(engine.settings.helper.weatherPlace == "Lisbon")
        precondition(weather.creditUrl == "https://open-meteo.com/")
        try buddy.click(.source(weather.creditUrl))
        try await buddy.say("And tomorrow?")
        try await buddy.escape()
        try await buddy.say("Will it rain this weekend?")
        precondition(engine.looks == Array(repeating: .weather(place: "Lisbon"), count: 3), "\(engine.looks)")
        try await buddy.escape()
        buddy.agent.request(.forgetPlace)
        precondition(engine.settings.helper.weatherPlace == nil)

        // A place that nobody knows, no connection, and an answer that comes after Escape.
        engine.found = { _ in .nothing }
        try await buddy.say("What’s the weather in Lisbon?")
        precondition(buddy.card?.title == "Buddy found no place called Lisbon" && buddy.threads.show == nil && engine.settings.helper.weatherPlace == nil)
        engine.found = { _ in .failed(.offline) }
        try await buddy.say("What’s the weather in Lisbon?")
        precondition(buddy.card?.title == "No connection", "\(String(describing: buddy.card))")
        try await buddy.escape()
        engine.found = { _ in
            try? await Task.sleep(for: .milliseconds(900))
            return .weather(.sample(now: HelperAgent.now))
        }
        try await buddy.say("What’s the weather in Lisbon?")
        precondition(buddy.card?.mark == .asking && buddy.card?.title == "Looking it up…", "\(String(describing: buddy.card))")
        try await buddy.escape()
        try await Task.sleep(for: .milliseconds(900))
        precondition(buddy.card == nil, "\(String(describing: buddy.card))")
        print("PASS the weather of a place, asking for one, following up, and no answer")
    }

    /// The live chat has its field below whatever he shows, and nothing covers the other.
    private static func checkShownInChat() async throws {
        let buddy = Shown()
        defer { buddy.agent.stop() }
        buddy.engine.found = { _ in .weather(.sample(now: HelperAgent.now)) }
        for event in [EngineEvent.chatStarted, .statusChanged(.recording(.handsFree))] {
            buddy.agent.receive(event)
            buddy.pill.receive(event)
        }
        try await buddy.say("What’s the weather in Lisbon?")
        guard case .weather(let weather)? = buddy.threads.show, let view = buddy.view else { throw EngineFailure(message: "No weather in a chat") }
        guard let field = view.subviews.first(where: { $0 is NSTextField }), let credit = view.button(for: .source(weather.creditUrl)) else {
            throw EngineFailure(message: "The weather in a chat has no field or no link")
        }
        precondition(!field.frame.intersects(credit.frame) && credit.frame.minY > field.frame.maxY, "\(field.frame) \(credit.frame)")
        precondition(view.accessibilityLabel()?.hasPrefix(CoreCopy.statusListening) == true, "\(view.accessibilityLabel() ?? "")")
        for event in [EngineEvent.chatEnded(answersTheRest: false), .statusChanged(.ready)] {
            buddy.agent.receive(event)
            buddy.pill.receive(event)
        }
        try await Task.sleep(for: .milliseconds(500))
        precondition(buddy.card == nil, "\(String(describing: buddy.card))")
        print("PASS what Buddy shows in a live chat stands above the field")
    }

    private static func checkShownPictures() async throws {
        let buddy = Shown()
        defer { buddy.agent.stop() }
        let engine = buddy.engine, hills = PictureSample.hills
        engine.pictures = [hills[0].found.image: hills[0].bytes, hills[1].found.image: Data("no picture".utf8), hills[2].found.image: hills[2].bytes]
        engine.found = { _ in .pictures(hills.map(\.found)) }
        try await buddy.say("What does Made-up Hill look like?")
        precondition(engine.looks == [.pictures(subject: "Made-up Hill", most: 3)] && engine.questions.isEmpty, "\(engine.looks)")
        // What is no picture is left out.
        guard case .pictures(let shown)? = buddy.threads.show else { throw EngineFailure(message: "No pictures") }
        precondition(shown.all.map(\.title) == ["Made-up Hill", "Made-up Hill Lake"] && buddy.spoken.contains("Made-up Hill Lake"), buddy.spoken)
        precondition(buddy.agent.images.count == 2 && buddy.agent.images[hills[0].found.image]?.width == 960)
        try buddy.click(.source(hills[2].found.url))
        precondition(buddy.view?.button(for: .source(hills[2].found.url))?.accessibilityLabel() == "Open Made-up Hill Lake on Wikipedia. Picture: Ada Example · CC BY-SA 4.0 · Wikipedia")
        try await buddy.escape()
        precondition(buddy.card == nil && buddy.agent.images.isEmpty, "A picture outlived its card")

        engine.found = { _ in .nothing }
        try await buddy.say("Show me a picture of a Xyzzy")
        precondition(buddy.card?.title == "Buddy found no picture of Xyzzy" && buddy.threads.show == nil, "\(String(describing: buddy.card))")
        // Pages with a picture that does not come are no answer.
        engine.found = { _ in .pictures([hills[1].found]) }
        try await buddy.say("Show me a picture of Made-up Tower")
        precondition(buddy.card?.title == "Buddy couldn’t look that up", "\(String(describing: buddy.card))")
        try await buddy.escape()
        print("PASS pictures with who made them, a click for the page, and no picture")
    }

    private static func checkShownMap() async throws {
        let buddy = Shown(), places = PlaceSample()
        defer { buddy.agent.stop() }
        buddy.agent.places = places
        // Where that is, nobody knows. He asks.
        try await buddy.say("Show me sushi near me")
        precondition(places.asked.isEmpty && buddy.card?.title == "Where?", "\(String(describing: buddy.card))")
        try await buddy.say("Lisbon")
        precondition(places.asked.map(\.what) == ["sushi"] && places.asked.map(\.place) == ["Lisbon"] && buddy.engine.questions.isEmpty && buddy.engine.looks.isEmpty)
        guard case .map(let map)? = buddy.threads.show else { throw EngineFailure(message: "No map") }
        precondition(buddy.card?.title == "Sushi · Lisbon" && map.places.count == 3 && buddy.spoken.contains("Little Example, 2 Example Street, Lisbon") && buddy.agent.images.count == 1, buddy.spoken)
        try buddy.click(.source(map.url))
        try buddy.click(.source(map.places[1].url))
        precondition(map.places.allSatisfy { $0.url.hasPrefix("https://maps.apple.com/?ll=38.7") } && buddy.engine.settings.helper.weatherPlace == nil)
        try await buddy.say("And in Porto?")
        precondition(places.asked.last?.place == "Porto")
        try await buddy.escape()
        precondition(buddy.agent.images.isEmpty)
        places.names = []
        try await buddy.say("Show me sushi in Lisbon")
        precondition(buddy.card?.title == "Buddy found no sushi in Lisbon" && buddy.threads.show == nil, "\(String(describing: buddy.card))")
        places.names = nil
        try await buddy.say("Where is the Prado?")
        precondition(buddy.card?.title == "No connection", "\(String(describing: buddy.card))")
        try await buddy.escape()
        print("PASS places on a map, asking where, another place, and none")
    }

    /// History is made up, and what is copied goes to a clipboard of this check.
    private static func checkRecall() async throws {
        guard deliveryBoard.name != .general else { throw EngineFailure(message: "This check needs a private pasteboard") }
        let buddy = Shown(), engine = buddy.engine, now = HelperAgent.now
        defer { buddy.agent.stop() }
        let first = "The landlord called.\n\nHe wants the key back.", second = "Write to the landlord about the heating."
        engine.found = { look in
            guard case .dictations(let wanted) = look else { return .nothing }
            if wanted.stems == ["invoice"] { return .dictations(FfiMemory()) }
            let all = [FfiMemory.Dictation(text: first, at: now - 60_000, app: "Notes"), .init(text: second, at: now - 86_400_000, app: "Mail")]
            return .dictations(FfiMemory(all: wanted.isLast ? [all[0]] : all))
        }
        func copied() -> String? { deliveryBoard.string(forType: .string) }
        try await buddy.say("What did I say about the landlord?")
        guard case .dictations(let shown)? = buddy.threads.show else { throw EngineFailure(message: "No dictations: \(String(describing: buddy.card))") }
        precondition(shown.all.map(\.app) == ["Notes", "Mail"] && shown.all[0].pieces.contains { $0.isFound && $0.text.contains("landlord") })
        precondition(buddy.spoken.contains("He wants the key back.") && buddy.spoken.contains("Mail"), buddy.spoken)
        try buddy.click(.step(.copy(text: first)))
        guard let view = buddy.view, let button = view.button(for: .step(.copy(text: second))) else { throw EngineFailure(message: "The second one has no click") }
        click(button.convert(CGPoint(x: button.bounds.midX, y: button.bounds.midY), to: nil), in: view.window!)
        try await Task.sleep(for: .milliseconds(200))
        precondition(copied() == second && buddy.pill.state?.completed == true, "\(copied() ?? "nothing") \(String(describing: buddy.pill.state))")
        try await Task.sleep(for: .milliseconds(2500))

        try await buddy.say("Copy my last dictation")
        precondition(copied() == first && buddy.card?.title == "Your last dictation is copied", "\(copied() ?? "nothing") \(String(describing: buddy.card))")
        try await buddy.say("What did I say about the invoice?")
        precondition(buddy.card?.title == "No dictation about the invoice" && buddy.threads.show == nil, "\(String(describing: buddy.card))")
        engine.found = { _ in .dictations(FfiMemory(isOn: false)) }
        try await buddy.say("Copy my last dictation")
        precondition(buddy.card?.title == "History is off" && copied() == first, "\(String(describing: buddy.card))")

        // Nothing of it goes to a service with the next question.
        engine.found = { _ in .dictations(FfiMemory(all: [.init(text: first, at: now, app: "Notes")])) }
        engine.settings.providers = [ProviderConfig(id: "made-up", name: "Made-up", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "made-up"
        buddy.agent.settingsChanged()
        try await buddy.say("What did I just dictate?")
        precondition(buddy.threads.show != nil && engine.questions.isEmpty)
        engine.answer = { .answered(id: $0, answer: "Far.") }
        try await buddy.say("How far is the moon?")
        precondition(engine.questions.count == 1 && !engine.questions[0].contains("landlord") && !engine.questions[0].contains("key back"), "\(engine.questions)")
        try await buddy.escape()

        // A visual that comes with an answer stands below it, and its line is seen by nobody.
        engine.answer = { .answered(id: $0, answer: "Take the direct one.\nSHOW: {\"title\":\"Lisbon to Oslo\",\"blocks\":[{\"type\":\"compare\",\"items\":[{\"label\":\"Direct\",\"value\":\"$240\"},{\"label\":\"One stop\",\"value\":\"$165\"}]}]}") }
        try await buddy.say("Which of the two should I take?")
        guard case .board(let board)? = buddy.threads.show else { throw EngineFailure(message: "No visual: \(String(describing: buddy.card))") }
        precondition(board.title == "Lisbon to Oslo" && buddy.card?.line == "Take the direct one." && buddy.spoken.contains("$165"), buddy.spoken)
        try await buddy.escape()

        // In a chat the card stays after a click.
        for event in [EngineEvent.chatStarted, .statusChanged(.recording(.handsFree))] {
            buddy.agent.receive(event)
            buddy.pill.receive(event)
        }
        try await buddy.say("What did I just dictate?")
        deliveryBoard.clearContents()
        guard buddy.view?.button(for: .step(.copy(text: first)))?.accessibilityPerformPress() == true else { throw EngineFailure(message: "No click in a chat") }
        try await Task.sleep(for: .milliseconds(200))
        guard let field = buddy.view?.subviews.first(where: { $0 is NSTextField }), let row = buddy.view?.button(for: .step(.copy(text: first))) else { throw EngineFailure(message: "The card of the chat is gone") }
        precondition(copied() == first && row.frame.minY > field.frame.maxY && buddy.threads.show != nil)
        for event in [EngineEvent.chatEnded(answersTheRest: false), .statusChanged(.ready)] {
            buddy.agent.receive(event)
            buddy.pill.receive(event)
        }
        try await Task.sleep(for: .milliseconds(500))
        print("PASS dictations from History: found, copied by a click and by voice, none, History off, and never sent")
    }

    /// The file is the real one of this check's own folder, and no service is asked.
    private static func checkSpending() async throws {
        guard let home = ProcessInfo.processInfo.environment["INFLECT_HOME"], !home.isEmpty else { throw EngineFailure(message: "This check needs a folder of its own") }
        let file = URL(fileURLWithPath: home).appendingPathComponent("model-usage.jsonl")
        let buddy = Shown(), engine = buddy.engine, now = HelperAgent.now
        defer {
            buddy.agent.stop()
            try? FileManager.default.removeItem(at: file)
        }
        engine.settings.providers = [ProviderConfig(id: "made-up", name: "Made-up", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
        engine.settings.helper.answers = "made-up"
        buddy.agent.settingsChanged()
        try await buddy.say("How much have we spent on AI today?")
        precondition(buddy.card?.title == "Nothing counted yet" && buddy.threads.show == nil, "\(String(describing: buddy.card))")
        let line = #"{"at":\#(now),"reason":"Buddy","service":"Made-up","model":"a/b","used":{"input":1500,"output":500},"cost":{"Told":{"0":310000000}}}"#
        try "\(line)\n".write(to: file, atomically: true, encoding: .utf8)
        try await buddy.say("How much have we spent on AI today?")
        guard case .board(let board)? = buddy.threads.show else { throw EngineFailure(message: "No numbers: \(String(describing: buddy.card))") }
        precondition(board.blocks.count == 1 && buddy.card?.title == "AI spend today" && buddy.spoken.contains("$0.31") && buddy.spoken.contains("1.5K in, 500 out"), buddy.spoken)
        try await buddy.say("By model")
        guard case .board(let models)? = buddy.threads.show else { throw EngineFailure(message: "No models: \(String(describing: buddy.card))") }
        precondition(models.blocks.count == 2 && engine.questions.isEmpty, "\(engine.questions)")
        try await buddy.escape()
        print("PASS what the services cost: nothing yet, today, by model, and no service asked")
    }

    /// A widget that a service put together is drawn, kept without asking anybody, and there for a new Buddy, as after a
    /// new start.
    private static func checkWidgets() async throws {
        guard let home = ProcessInfo.processInfo.environment["INFLECT_HOME"], !home.isEmpty else { throw EngineFailure(message: "This check needs a folder of its own") }
        let file = URL(fileURLWithPath: home).appendingPathComponent("buddy-widgets.json")
        try? FileManager.default.removeItem(at: file)
        defer { try? FileManager.default.removeItem(at: file) }
        func buddy(_ price: String) -> Shown {
            let buddy = Shown()
            buddy.engine.settings.providers = [ProviderConfig(id: "made-up", name: "Made-up", kind: .openAiCompatible(baseUrl: "https://a.example/v1", model: "m", key: nil))]
            buddy.engine.settings.helper.answers = "made-up"
            let line = #"SHOW: {"title":"Costs","row":[{"type":"ring","label":"Saved","value":"$300","of":"$400"},{"type":"pie","items":[{"label":"Rent","value":"PRICE"},{"label":"Food","value":"$310"}]}]}"#
            buddy.engine.answer = { .answered(id: $0, answer: "Most of it is rent.\n" + line.replacing("PRICE", with: price)) }
            buddy.agent.settingsChanged()
            return buddy
        }
        func parts(_ buddy: Shown) throws -> FfiShownBoard.Group {
            guard case .board(let board)? = buddy.threads.show, case .group(let group)? = board.blocks.first?.shape else { throw EngineFailure(message: "No widget: \(String(describing: buddy.card))") }
            return group
        }
        let first = buddy("$900")
        try await first.say("What did my made-up flat cost?")
        let row = try parts(first)
        precondition(row.flow == .row && row.parts.count == 2)
        precondition(first.spoken.contains("Rent, $900") && first.spoken.contains("Saved, $300 of $400") && !first.spoken.contains("SHOW"), first.spoken)
        // The larger one stands on a wider card, and all of it stays on that.
        let small = first.view.map { CGSize(width: $0.displayed.width, height: $0.displayed.height) } ?? .zero
        try await first.say("Make it bigger")
        let large = first.view.map { CGSize(width: $0.displayed.width, height: $0.displayed.height) } ?? .zero
        precondition(large.width > small.width && large.height > small.height && first.card?.line == "Most of it is rent.", "\(small) \(large) \(String(describing: first.card))")
        try await first.say("Save this as my budget widget")
        precondition(first.card?.title == "Kept as “Budget”" && first.engine.questions.count == 1, "\(String(describing: first.card))")
        precondition(FileManager.default.fileExists(atPath: file.path))
        try await first.escape()
        first.agent.stop()

        let later = buddy("$950")
        defer { later.agent.stop() }
        try await later.say("What widgets do I have?")
        precondition(later.card?.rows.map(\.title) == ["Budget"], "\(String(describing: later.card))")
        try await later.say("Show my budget widget")
        precondition(later.card?.title == "Budget" && later.card?.line == "Made today." && later.engine.questions.isEmpty, "\(String(describing: later.card))")
        let same = try parts(later)
        precondition(same.parts.count == 2 && later.spoken.contains("Rent, $900"), later.spoken)
        try await later.say("Update it")
        precondition(later.engine.questions.count == 1 && later.engine.questions[0].contains("What did my made-up flat cost?") && later.spoken.contains("Rent, $950"), later.spoken)
        try await later.say("Show my budget widget")
        precondition(later.spoken.contains("Rent, $950") && later.engine.questions.count == 1, later.spoken)
        try await later.say("Forget the budget widget")
        try await later.say("What widgets do I have?")
        precondition(later.card?.title == "No widgets yet", "\(String(describing: later.card))")
        try await later.escape()
        print("PASS a widget is drawn, made bigger, kept, shown by a new Buddy, renewed and forgotten")
    }

    private static func checkMac() async throws {
        let buddy = Shown(), mac = MacSample()
        defer { buddy.agent.stop() }
        buddy.agent.mac = mac
        try await buddy.say("How much battery do I have left?")
        precondition(buddy.card?.title == "Battery 62%" && buddy.card?.line == "About 3 hours 20 minutes left.", "\(String(describing: buddy.card))")
        try await buddy.say("How is my Mac doing?")
        precondition(buddy.spoken == "Battery: 62%. Storage: 96 GB free. Volume: 40%", buddy.spoken)
        try await buddy.say("Turn it up")
        precondition(mac.state.volume == FfiVolume(percent: 50, isMuted: false) && buddy.card?.title == "Volume 50%", "\(String(describing: buddy.card))")
        try await buddy.say("Mute")
        precondition(mac.state.volume?.isMuted == true && buddy.card?.title == "Muted")
        try await buddy.say("Undo that")
        precondition(mac.state.volume == FfiVolume(percent: 50, isMuted: false), "\(String(describing: mac.state.volume))")
        try await buddy.say("Set the volume to 100")
        mac.state.volume = nil
        try await buddy.say("Louder")
        precondition(buddy.card?.title == "Buddy can’t change the volume here", "\(String(describing: buddy.card))")
        try await buddy.say("What Wi-Fi am I on?")
        precondition(buddy.card?.title == "Buddy can’t see which Wi-Fi this is" && buddy.engine.questions.isEmpty && buddy.engine.looks.isEmpty)
        mac.played = .done(play: .next, title: "Made-up Song", by: "Ada Example")
        try await buddy.say("Next song")
        precondition(mac.plays == [.next] && buddy.card?.title == "Next song" && buddy.card?.line == "Made-up Song · Ada Example", "\(String(describing: buddy.card))")
        try await buddy.escape()

        // Two orders in a chat, one after the other.
        mac.state = MacSample.state
        for event in [EngineEvent.chatStarted, .statusChanged(.recording(.handsFree))] {
            buddy.agent.receive(event)
            buddy.pill.receive(event)
        }
        buddy.agent.receive(.talk("Louder"))
        buddy.agent.receive(.talk("Louder"))
        try await Task.sleep(for: .milliseconds(4_500))
        precondition(mac.state.volume?.percent == 60, "\(String(describing: mac.state.volume))")
        for event in [EngineEvent.chatEnded(answersTheRest: false), .statusChanged(.ready)] {
            buddy.agent.receive(event)
            buddy.pill.receive(event)
        }
        try await Task.sleep(for: .milliseconds(500))

        // What macOS says of a battery, in its own words.
        let source: [String: Any] = ["Type": "InternalBattery", "Is Present": true, "Current Capacity": 40, "Max Capacity": 80, "Is Charging": false, "Power Source State": "Battery Power", "Time to Empty": 95, "Time to Full Charge": 0]
        precondition(ThisMac.battery(source) == FfiBattery(percent: 50, isPluggedIn: false, isCharging: false, minutes: 95))
        let charging = source.merging(["Is Charging": true, "Power Source State": "AC Power", "Time to Full Charge": -1]) { $1 }
        precondition(ThisMac.battery(charging) == FfiBattery(percent: 50, isPluggedIn: true, isCharging: true, minutes: nil))
        precondition(ThisMac.battery(source.merging(["Type": "UPS"]) { $1 }) == nil)
        let loud = FfiVolume(percent: 95, isMuted: true)
        precondition(ThisMac.wanted(FfiTurn(by: 10, isMuted: false), from: loud) == FfiVolume(percent: 100, isMuted: false) && ThisMac.wanted(FfiTurn(by: -100), from: loud).percent == 0)
        // Only reads, and changes nothing.
        let disk = await ThisMac().state(.storage).storage
        precondition(disk.map { $0.all > 0 && $0.free <= $0.all } == true)
        print("PASS the state of the Mac, the volume with undo and in a chat, and what macOS says of a battery")
    }

    /// No script runs here: the apps and their answers are made up.
    private static func checkMusic() async throws {
        final class Player {
            var how: String, refuses = false, sticks = false, orders: [FfiPlay] = []
            init(_ how: String) { self.how = how }
        }
        func apps(_ players: [String: Player]) -> MusicApps {
            let music = MusicApps()
            music.isRunning = { players[$0.name] != nil }
            music.run = { source, _ in
                for app in MusicApps.all {
                    guard let player = players[app.name] else { continue }
                    if source == MusicApps.source(app, nil) { return player.refuses ? .refused : .said("\(player.how)\nSong of \(app.name)\nAda Example") }
                    for order in [FfiPlay.play, .pause, .next, .previous] where source == MusicApps.source(app, order) {
                        player.orders.append(order)
                        if !player.sticks { player.how = order == .pause ? "paused" : "playing" }
                        return .said("\(player.how)\nSong of \(app.name)\nAda Example")
                    }
                }
                return .failed
            }
            return music
        }
        func expect(_ players: [String: Player], _ play: FfiPlay, _ wanted: FfiPlayed, line: Int = #line) async throws {
            let came = await apps(players).play(play)
            guard came == wanted else { throw EngineFailure(message: "ShowCheck.swift:\(line) \(came)") }
        }
        let music = Player("paused"), spotify = Player("playing")
        // The one that plays is meant, and pause never starts anything.
        try await expect(["Music": music, "Spotify": spotify], .pause, .done(play: .pause, title: "Song of Spotify", by: "Ada Example"))
        precondition(music.orders.isEmpty && spotify.orders == [.pause])
        try await expect(["Music": music, "Spotify": spotify], .pause, .silent)
        try await expect(["Music": music], .next, .silent)
        precondition(music.orders.isEmpty)
        try await expect(["Music": music], .play, .done(play: .play, title: "Song of Music", by: "Ada Example"))
        try await expect(["Music": music], .play, .done(play: .play, title: "Song of Music", by: "Ada Example"))
        precondition(music.orders == [.play], "It was told to play twice")
        try await expect([:], .play, .notOpen)
        music.sticks = true
        try await expect(["Music": music], .pause, .failed(app: "Music"))
        music.refuses = true
        try await expect(["Music": music], .pause, .refused(app: "Music"))
        print("PASS play, pause and skip: only what plays, and what came of it")
        try await checkSong()
        try await checkWindow()
    }

    /// Nothing plays and no app opens.
    private static func checkSong() async throws {
        let music = MusicApps()
        var ran: [(String, [String])] = [], opened: [String] = [], says = MusicApps.Answer.said("playing\nLooking Back\nAda Example")
        var installed: Set<String> = ["Music", "Spotify"]
        music.isRunning = { _ in false }
        music.isInstalled = { installed.contains($0.name) }
        music.run = { ran.append(($0, $1)); return says }
        music.open = { opened.append($0.absoluteString); return true }
        let song = FfiSong(title: "Looking \"Back\" & more", by: "Ada", app: "Spotify")
        let came1 = await music.play(song)
        precondition(came1 == nil && ran.isEmpty, "Spotify has to have the link first")
        var found = song
        found.track = "7J1uxwnxfQLu4APicE5Rnj"
        let came2 = await music.play(found)
        precondition(came2 == .done(play: .play, title: "Looking Back", by: "Ada Example"))
        // What was said is given to the script, and is no part of it.
        precondition(ran.map(\.1) == [["spotify:track:7J1uxwnxfQLu4APicE5Rnj"]] && !ran[0].0.contains("Looking"))
        found.track = ""
        found.isLookedUp = true
        let came3 = await music.play(found)
        precondition(came3 == .searched(app: "Spotify") && opened == ["spotify:search:Looking%20%22Back%22%20%26%20more%20Ada"], "\(opened)")
        let own = FfiSong(title: "Looking Back", app: "Music")
        let came4 = await music.play(own)
        precondition(came4 == .done(play: .play, title: "Looking Back", by: "Ada Example") && ran.last?.1 == ["Looking Back", "", "1"])
        says = .said("none")
        let came5 = await music.play(own)
        precondition(came5 == .searched(app: "Music") && opened.last == "music://music.apple.com/search?term=Looking%20Back")
        says = .refused
        let came6 = await music.play(own)
        precondition(came6 == .refused(app: "Music"))
        installed = ["Music"]
        let came7 = await music.play(song)
        precondition(came7 == .noApp(app: "Spotify"))

        let buddy = Shown()
        defer { buddy.agent.stop() }
        let mac = MacSample()
        buddy.agent.mac = mac
        try await buddy.say("Can you play Looking Back on Spotify?")
        // Nobody answers questions here, so there is no link to come.
        precondition(mac.songs.count == 2 && mac.songs[1].isLookedUp && buddy.card?.title == "Spotify has it in its search", "\(mac.songs) \(String(describing: buddy.card))")
        try await buddy.escape()
        try await buddy.say("Can you put it in the center of the screen?")
        precondition(mac.spots == [.center] && buddy.card?.title == "In the center" && buddy.card?.line == "Made-up · 1280 × 720", "\(String(describing: buddy.card))")
        // Each of them goes to the shell and comes back as what it was.
        for (words, place, title) in [("Make it 16 by 9 though.", FfiWindowPlace.ratio(wide: 16, high: 9), "16:9"), ("make it 1280 by 720", .size(wide: 1280, high: 720), "New size"),
                                      ("make it bigger", .scale(percent: 125), "Bigger"), ("put it in the top right corner", .topRight, "In the corner"), ("undo that", .back, "Back as it was")] {
            try await buddy.say(words)
            precondition(mac.spots.last == place && buddy.card?.title == title, "\(words): \(mac.spots) \(String(describing: buddy.card))")
        }
        try await buddy.escape()
        print("PASS one song by its link, in the library or in the search of its app")
    }

    private static func checkWindow() async throws {
        let free = CGRect(x: 100, y: 30, width: 1001, height: 700), now = CGRect(x: 120, y: 40, width: 400, height: 300)
        func frame(_ to: FfiWindowPlace, _ from: CGRect? = nil) -> CGRect { FrontWindow.frame(to, from ?? now, on: free) }
        precondition(frame(.center) == CGRect(x: 401, y: 230, width: 400, height: 300), "\(frame(.center))")
        precondition(frame(.ratio(wide: 16, high: 9)).size == CGSize(width: 400, height: 225))
        // Too wide for the height of the screen.
        let tall = frame(.ratio(wide: 1, high: 1), CGRect(x: 100, y: 30, width: 1001, height: 300))
        precondition(tall.size == CGSize(width: 700, height: 700), "\(tall)")
        precondition(frame(.size(wide: 1920, high: 1080)) == free && frame(.scale(percent: 125)).size == CGSize(width: 500, height: 375) && frame(.scale(percent: 50)).size == CGSize(width: 200, height: 150))
        let all: [FfiWindowPlace] = [.center, .left, .right, .top, .bottom, .topLeft, .topRight, .bottomLeft, .bottomRight, .full, .nextScreen, .ratio(wide: 16, high: 9), .ratio(wide: 9, high: 16), .size(wide: 900, high: 600), .scale(percent: 200)]
        for place in all { for from in [now, CGRect(x: -900, y: 900, width: 2000, height: 200)] { precondition(free.contains(frame(place, from)), "\(place) \(frame(place, from))") } }
        precondition(!frame(.left).intersects(frame(.right)) && !frame(.topLeft).intersects(frame(.bottomRight)))
        print("PASS where a window goes")
    }

    private static func checkShownShot() async throws {
        let buddy = Shown()
        defer { buddy.agent.stop() }
        try await buddy.say("Show me my last screenshot")
        precondition(buddy.card?.title == "No screenshot yet", "\(String(describing: buddy.card))")
        try await buddy.escape()
        let file = FileManager.default.temporaryDirectory.appending(path: "onset-check-\(UUID().uuidString).jpg")
        try PictureSample.hills[0].bytes.write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        buddy.shots.answer = .shotSaved(path: file.path)
        try await buddy.say("Take a screenshot", wait: 900)
        try await buddy.say("Show me my last screenshot")
        guard case .shot(let shot)? = buddy.threads.show else { throw EngineFailure(message: "No screenshot") }
        precondition(shot.path == file.path && shot.width == 960 && buddy.card?.line == file.lastPathComponent && buddy.agent.images.count == 1)
        try buddy.click(.step(.reveal(path: file.path)))
        try await buddy.escape()
        try FileManager.default.removeItem(at: file)
        try await buddy.say("Show me my last screenshot")
        precondition(buddy.card?.title == "The last screenshot is gone" && buddy.threads.show == nil, "\(String(describing: buddy.card))")
        try await buddy.escape()
        print("PASS the last screenshot, none yet, and one that is gone")
    }
}
#endif
