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
            try await buddy.escape()
            precondition(buddy.card == nil)
            print("PASS the week is shown as days, and a click opens the event")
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
