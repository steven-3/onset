#if BEHAVIOR || WALKTHROUGH
import InflectCore
import SwiftUI

extension HelperSample {
    /// The card on the screen, with what it shows.
    func shownPicture(_ images: [String: CGImage] = [:]) -> BarPicture? {
        guard let alert = view().alert else { return nil }
        return BarPicture(.alert(alert), threads: ThreadExtras(desk.threads(now: now), beside: alert, images: images))
    }

    /// Says `words`, and carries out what comes of them one after the other. All of it works, but for `fails`.
    func pullUp(_ words: String, fails: FfiTalkDone? = nil) {
        var words: String? = words
        while let said = words {
            let order = order(said)
            let done: FfiTalkDone? = switch order {
            case .openApp: .appOpened
            case .openFile(_, let shows): .fileWent(shows ? .shown : .opened)
            case .openFolder: .fileWent(.opened)
            case .handle: .handled(.done)
            case .openPane: .paneOpened(true)
            case .sleepDisplay: .displaySlept(true)
            case .turn: .turned(before: FfiVolume(percent: 40, isMuted: false), now: FfiVolume(percent: 30, isMuted: false))
            case .arrange(let to, let app, _): .arranged(.done(to: to, app: URL(filePath: app).deletingPathExtension().lastPathComponent, wide: 960, high: 1055))
            case .remind: .reminded(id: "made")
            default: nil
            }
            if let done = fails ?? done { desk.talkDone(done: done, now: now) }
            _ = view()
            words = desk.nextWords(now: now)
        }
    }

    /// A made-up week from a Tuesday on.
    static func week() -> AgendaItems {
        typealias Sample = AgendaSample
        func whole(_ first: Int, _ last: Int, _ title: String) -> FfiAgendaEvent {
            FfiAgendaEvent(id: title, title: title, place: "", texts: [], start: Sample.time(first, "0:00"), end: Sample.time(last + 1, "0:00") - 1000,
                           travelMs: 0, allDay: true, skipped: false)
        }
        return AgendaItems(events: [
            Sample.event(0, "10:30", "Design review", call: true), Sample.event(0, "13:15", "Lunch with Ada"),
            Sample.event(1, "9:00", "Dentist"), Sample.event(3, "11:00", "Studio visit"), whole(3, 5, "Trip to Lisbon"),
            Sample.event(4, "19:30", "Concert in the old town hall, doors open an hour before"),
        ], reminders: [Sample.reminder("18:00", "Water the plants")])
    }
}

/// An answer with a board, made up. The engine made the boards in this file, and a test there says so.
private struct BoardSample: Decodable {
    let name: String
    let question: String
    let answer: String
    let json: String
    let board: FfiShownBoard

    var untitled: FfiShownBoard {
        var board = board
        board.title = ""
        return board
    }

    /// From the folder of the repository.
    static func all() throws -> [BoardSample] {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try decoder.decode([BoardSample].self, from: Data(contentsOf: URL(filePath: "blood/engine/helper/ask/boards.json")))
    }

    @MainActor func picture(sources: [FfiSource] = []) -> BarPicture {
        BarPicture(.alert(HelperAlert(mark: .answer, title: question, what: "", line: answer, rows: [], button: CoreCopy.copy, step: .copy(text: answer), canWait: false, canStop: false)),
                   threads: ThreadExtras(sources: sources, show: .board(board)))
    }
}

extension FfiForecast {
    /// Made up, from the day of `now` on, in the time of Greenwich.
    static func sample(_ place: String = "Lisbon", _ country: String = "Portugal", now: UInt64 = AgendaSample.time(0, "9:00"), colder: Double = 0, codes: [UInt64] = [2, 1, 61, 80, 3, 0, 2]) -> FfiForecast {
        let now = Int64(now / 1000), begin = now - now % 86_400
        func code(_ day: Int) -> UInt64 { codes[day % codes.count] }
        func rain(_ day: Int) -> UInt64 { [51, 61, 71, 80, 95].contains(code(day)) ? 80 : 5 }
        let hours = (0..<15 * 24).map { hour in
            let warm = 13.5 - 4.5 * cos((Double(hour % 24) - 3) / 24 * 2 * .pi) - colder - Double(hour / 24 % 3)
            return Hour(at: begin + Int64(hour) * 3600, temperature: warm, rain: (9...17).contains(hour % 24) ? rain(hour / 24) : 5, code: code(hour / 24), isDay: (8...17).contains(hour % 24))
        }
        let days = (0..<15).map { day in
            Day(at: begin + Int64(day) * 86_400, code: code(day), high: 18 - colder - Double(day % 3), low: 9 - colder - Double(day % 3), rain: rain(day))
        }
        return FfiForecast(place: place, country: country, offset: 0, now: Now(at: now, temperature: 13.2 - colder, code: code(0), isDay: true), hours: hours, days: days)
    }
}

/// A drawn landscape in place of a photograph, wide or upright.
struct PictureSample {
    let found: FfiFoundPicture
    let image: CGImage

    static let hills: [PictureSample] = [("Made-up Hill", "Hill in a made-up country", 960, 640), ("Made-up Tower", "Tower beside the hill", 640, 960), ("Made-up Hill Lake", "Lake", 900, 700)].enumerated().compactMap { index, it in
        let (title, about, width, height) = it
        guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        let size = CGSize(width: width, height: height), hue = 0.55 + 0.06 * CGFloat(index)
        let sky = CGGradient(colorsSpace: nil, colors: [NSColor(hue: 0.09, saturation: 0.35, brightness: 0.95, alpha: 1).cgColor, NSColor(hue: hue, saturation: 0.4, brightness: 0.75, alpha: 1).cgColor] as CFArray, locations: [0.3, 1])!
        context.drawLinearGradient(sky, start: .zero, end: CGPoint(x: 0, y: size.height), options: [])
        for step in 0..<4 {
            let path = CGMutablePath(), top = size.height * (0.5 - 0.11 * CGFloat(step))
            path.move(to: .zero)
            for x in stride(from: 0, through: size.width, by: 8) { path.addLine(to: CGPoint(x: x, y: top + sin(x / size.width * (3 + CGFloat(step)) + CGFloat(step * 2 + index)) * size.height * 0.07)) }
            path.addLine(to: CGPoint(x: size.width, y: 0))
            context.addPath(path)
            context.setFillColor(NSColor(hue: 0.35 + 0.02 * CGFloat(step), saturation: 0.35, brightness: 0.62 - 0.12 * CGFloat(step), alpha: 1).cgColor)
            context.fillPath()
        }
        guard let image = context.makeImage() else { return nil }
        let found = FfiFoundPicture(title: title, about: about, url: "https://en.wikipedia.org/wiki/Made-up_\(index)", image: "https://upload.wikimedia.org/made-up/\(index).jpg",
                                    width: UInt64(width), height: UInt64(height), by: "Ada Example", licence: "CC BY-SA 4.0")
        return PictureSample(found: found, image: image)
    }

    var bytes: Data { NSBitmapImageRep(cgImage: image).representation(using: .jpeg, properties: [:]) ?? Data() }
}

extension SnapshotRenderer {
    /// --render-motion <folder> --show: what Buddy shows, on both kinds of screens.
    static func showBoards(to directory: URL) throws {
        func asked(_ words: String, _ items: AgendaItems = HelperSample.week(), clock: String = "9:00") -> BarPicture? {
            let sample = HelperSample(nil)
            sample.agenda(clock, items)
            sample.say(words)
            return sample.shownPicture()
        }
        var full = HelperSample.week()
        for day in 0..<6 { for hour in 0..<4 { full.events.append(AgendaSample.event(day, "\(14 + hour):00", "Interview \(day * 4 + hour + 1)")) } }
        func looked(_ words: String, _ found: FfiFound, clock: String = "9:00", images: [String: CGImage] = [:]) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.agenda(clock, HelperSample.week())
            sample.say(words) { .looked(id: $0, found: found) }
            return sample.shownPicture(images)
        }
        func mapped(_ words: String, _ itself: String) -> BarPicture? {
            let found = PlaceSample().made(itself.isEmpty ? "sushi" : "", in: itself.isEmpty ? "Lisbon" : itself, size: MapParts.size)
            return looked(words, .map(found.spots), images: found.map.map { [MapParts.image: $0] } ?? [:])
        }
        func saved(_ found: FfiFound, _ images: [String: CGImage] = [:]) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.agenda("9:00", HelperSample.week())
            sample.desk.talkDone(done: .shotSaved(path: "/made-up/Screenshot 2026-12-28 at 09.00.00.png"), now: sample.now)
            sample.say("Show me my last screenshot") { .looked(id: $0, found: found) }
            return sample.shownPicture(images)
        }
        func shot(_ wide: Bool) -> BarPicture? {
            let image = PictureSample.hills[wide ? 0 : 1].image
            return saved(.shot(width: UInt64(image.width), height: UInt64(image.height)), ["/made-up/Screenshot 2026-12-28 at 09.00.00.png": image])
        }
        let hills = PictureSample.hills, wide = hills[0], all = FfiFound.pictures(hills.map(\.found))
        let images = Dictionary(uniqueKeysWithValues: hills.map { ($0.found.image, $0.image) })
        let snow = FfiForecast.sample("Oslo", "Norway", now: AgendaSample.time(0, "14:00"), colder: 14, codes: [71, 3, 2])
        func recalled(_ words: String, _ all: [(String, Int, String, String)], more: Bool = false, copied: Bool = false) -> BarPicture? {
            looked(words, .dictations(FfiMemory(all: all.map { .init(text: $0.3, at: AgendaSample.time($0.1, $0.2), app: $0.0) }, hasMore: more, isCopied: copied)))
        }
        let landlord = [
            ("Mail", 0, "8:12", "Hi Ada, the landlord called back this morning. He will send somebody for the heating on Thursday, and he wants to know whether the new windows are fine."),
            ("Notes", -1, "17:40", "Ask the landlord about the second key."),
            ("Messages", -4, "11:05", "I told you that our landlord’s letter came a week late, so we still have until the end of the month to answer it. Can you look at it with me tonight? I would like to have a second pair of eyes on it."),
            ("Slack", -60, "9:30", "Landlords do not have to agree to that."),
        ]
        /// The pointer is on the first one, and in a chat a click has just copied it.
        func pointed(_ bar: BarPicture?, copied: Bool = false) -> BarPicture? {
            guard var face = bar?.frame.layers.last?.face else { return nil }
            (face.hover, face.copied) = (.step(.copy(text: landlord[0].3)), copied)
            return BarPicture(frame: .settled(face))
        }
        func state(_ words: String, _ state: FfiMacState = MacSample.state) -> BarPicture? { looked(words, .mac(state)) }
        func did(_ words: String, _ done: FfiTalkDone) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.agenda("9:00", HelperSample.week())
            sample.say(words) { _ in done }
            return sample.shownPicture()
        }
        func pulled(_ words: String, fails: FfiTalkDone? = nil, files: [FfiFile] = FileSample.all) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.agenda("9:00", HelperSample.week())
            sample.files = files
            sample.pullUp(words, fails: fails)
            return sample.shownPicture()
        }
        /// The pointer is on a part of the second row.
        func overRow(_ bar: BarPicture?, shows: Bool) -> BarPicture? {
            guard var face = bar?.frame.layers.last?.face else { return nil }
            face.hover = .pickFile(1, shows: shows)
            return BarPicture(frame: .settled(face))
        }
        let samples = try BoardSample.all()
        func board(_ name: String, sources: [FfiSource] = []) -> BarPicture? { samples.first { $0.name == name }?.picture(sources: sources) }
        /// As a kept one, which nobody was asked for.
        func kept(_ name: String, _ title: String) -> BarPicture? {
            guard let sample = samples.first(where: { $0.name == name }) else { return nil }
            return BarPicture(.alert(HelperAlert(mark: .list, title: title, what: "", line: "Made on December 21. Say “update it” for new numbers.", rows: [], button: "", step: .nothing, canWait: false, canStop: false)),
                              threads: ThreadExtras(show: .board(sample.untitled)))
        }
        /// What the engine says about them, after an answer that had one.
        func widgets(_ words: String) -> BarPicture? {
            let sample = HelperSample(nil)
            for (name, title) in [("trip", "trip"), ("dashboard", "shop")] {
                guard let one = samples.first(where: { $0.name == name }) else { return nil }
                sample.say(one.question) { .answered(id: $0, answer: one.answer + "\nSHOW: " + one.json) }
                if words.hasPrefix("Keep") { break }
                sample.say("Keep this as my \(title) widget")
            }
            sample.say(words)
            return sample.shownPicture()
        }
        let pages = [FfiSource(host: "example.com", url: "https://example.com/a", label: "Open example.com"), FfiSource(host: "fares.example.org", url: "https://fares.example.org", label: "Open fares.example.org")]
        var long = HelperSample.week()
        long.events += [AgendaSample.event(2, "20:00", "Wednesday night: trash + bottles/cans/paper to the curb"), AgendaSample.event(1, "15:30", "Donaudampfschifffahrtsgesellschaft")]
        /// The same days after "horizontal".
        func turned(_ words: String, _ items: AgendaItems = HelperSample.week()) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.agenda("9:00", items)
            sample.say(words)
            sample.say("Can you put it in a horizontal format?")
            return sample.shownPicture()
        }
        let budget = "Open the budget spreadsheet", several = pulled("Open the budget file")
        let boards: [(String, [BarPicture?])] = [
            ("files", [several, overRow(several, shows: false), overRow(several, shows: true), pulled(budget, files: Array(FileSample.all.prefix(2)))]),
            ("files-one", [pulled("Open my resume"), pulled("Open the last thing I downloaded", files: [FileSample.all[7]]), pulled("Open the passport file"), pulled("Open my resume", fails: .fileWent(.failed))]),
            ("running", [pulled("What’s open?"), pulled("Quit Mail"), pulled("Quit Mail", fails: .handled(.waits)), pulled("Hide everything except Safari"), pulled("Turn on Bluetooth")]),
            ("steps", [pulled("Open Safari and Mail side by side"), pulled("Turn the volume down, open the budget 2027 spreadsheet and remind me at 5 to call Ada"), pulled("Open Safari, Photoshop and YouTube")]),
            ("pull-up-chat", [inChat(several), inChat(pulled("Open Safari and Mail side by side")), inChat(pulled("What’s open?"))]),
            ("board-compare", [board("flights"), board("fares", sources: pages), board("three"), board("rows")]),
            ("board-amounts", [board("bars"), board("line"), board("spending"), board("numbers")]),
            ("board-steps", [board("steps"), board("plan"), board("checklist"), board("long")]),
            ("widget-days", [board("month"), board("hours"), board("heat"), board("habits")]),
            ("widget-charts", [board("stacked"), board("lines"), board("columns"), board("columns-one")]),
            ("widget-parts", [board("rings"), board("pie"), board("broken"), board("habit-tiles")]),
            ("widget-mixed", [board("dashboard"), board("trip")]),
            ("widget-long", [board("words"), board("toomuch")]),
            ("widget-large", [board("large"), kept("trip", "Lisbon"), kept("columns-one", "Steps")]),
            ("widget-chat", [inChat(board("dashboard")), inChat(board("month"))]),
            ("widget-words", [widgets("Keep this as my trip widget"), widgets("What widgets do I have?"), widgets("Show my gym widget"), widgets("Forget the trip widget")]),
            ("board-chat", [inChat(board("fares")), inChat(board("line")), inChat(board("steps")), inChat(board("flights"))]),
            ("week-columns", [turned("What’s on this week?"), turned("What’s on this week?", full), turned("What’s on this week?", long), turned("What’s on this weekend?")]),
            ("week-columns-chat", [inChat(turned("What’s on this week?", long)), inChat(asked("What’s on this week?", long)), inChat(asked("What’s next?", AgendaItems(events: [AgendaSample.event(0, "10:30", "Design review"), AgendaSample.event(0, "20:00", "Wednesday night: trash + bottles/cans/paper to the curb"), AgendaSample.event(1, "9:00", "Dentist")])))]),
            ("spending", try SpendSample.pictures { asked($0, $1) }),
            ("dictations", [recalled("What did I say about the landlord?", landlord, more: true), recalled("What did I just dictate?", [landlord[2]]),
                            recalled("What did I say about the landlord’s letter last week?", [landlord[2]]), recalled("Copy my last dictation", [landlord[1]], copied: true),
                            recalled("What did I say about the invoice yesterday?", []), looked("What did I just dictate?", .dictations(FfiMemory(isOn: false)))]),
            ("dictations-pointer", [pointed(recalled("What did I say about the landlord?", landlord)), pointed(inChat(recalled("What did I say about the landlord?", landlord)), copied: true)]),
            ("dictations-chat", [inChat(recalled("What did I say about the landlord?", landlord)), inChat(did("Louder", .turned(before: MacSample.state.volume, now: FfiVolume(percent: 50, isMuted: false))))]),
            ("mac", [state("How is my Mac doing?"), state("How much battery do I have left?"), state("How much storage do I have left?"),
                     did("Turn it up", .turned(before: MacSample.state.volume, now: FfiVolume(percent: 50, isMuted: false))), did("Mute", .turned(before: nil, now: FfiVolume(percent: 50, isMuted: true))),
                     did("Louder", .turned(before: nil, now: nil)), asked("What Wi-Fi am I on?")]),
            ("music", [did("Next song", .played(.done(play: .next, title: "Made-up Song", by: "Ada Example"))), did("Pause", .played(.silent)), did("Pause", .played(.refused(app: "Music"))), did("Play", .played(.notOpen))]),
            ("week", [asked("What’s on this week?"), asked("What’s on this weekend?"), asked("What do I have on Friday?"), asked("What’s on this week?", full)]),
            ("weather", [looked("What’s the weather in Lisbon?", .weather(.sample())), looked("Will it snow in Oslo?", .weather(snow), clock: "14:00"),
                         looked("Will it rain in Lisbon on Thursday?", .weather(.sample())), looked("What’s the weather this weekend in Lisbon?", .weather(.sample()))]),
            ("pictures", [looked("Show me a picture of Made-up Hill", .pictures([wide.found]), images: images), looked("What does Made-up Hill look like?", all, images: images),
                          looked("Show me a picture of Made-up Tower", .pictures([hills[1].found]), images: images), looked("Show me a picture of a Xyzzy", .nothing)]),
            ("map", [mapped("Show me sushi in Lisbon", ""), mapped("Where is the Prado?", "the Prado"), looked("Show me sushi near me", .nothing), looked("Show me sushi in Lisbon", .failed(.offline))]),
            ("chat", [inChat(asked("What’s on this week?")), inChat(looked("What’s the weather in Lisbon?", .weather(.sample()))),
                      inChat(looked("What does Made-up Hill look like?", all, images: images)), inChat(mapped("Show me sushi in Lisbon", ""))]),
            ("screenshot", [shot(true), shot(false), saved(.nothing)]),
        ]
        // What the Buddy page says about it.
        let client = MockEngineClient()
        (client.settings.helper.talk, client.settings.helper.weatherPlace) = (true, "Lisbon")
        let store = Store(client)
        try writePair(to: directory, name: "page", size: CGSize(width: 760, height: 260)) {
            ShownGroup().padding(Space.section).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top).background(Onset.canvas).onset(store)
        }
        try write(boards, to: directory)
    }

    /// The same card while the chat is open.
    private static func inChat(_ bar: BarPicture?) -> BarPicture? {
        bar?.frame.layers.last.map { BarPicture($0.face.state, levels: Array(BarPicture.voice[9...13]), threads: $0.face.threads, chat: true) }
    }

    /// --render-motion <folder> --daily: the cards of a day, on both kinds of screens.
    static func dailyBoards(to directory: URL) throws {
        func rewritten(_ words: String, _ text: String, _ answer: String, isEditable: Bool = true, then: (HelperSample) -> Void = { _ in }) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.choice.readWindow = true
            sample.selected = .text(FfiSelection(place: "1", text: text, isEditable: isEditable))
            sample.say(words) { .answered(id: $0, answer: answer) }
            then(sample)
            return sample.shownPicture()
        }
        func said(_ words: String, reads: Bool = true) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.choice.readWindow = reads
            sample.say(words)
            return sample.shownPicture()
        }
        func replaced(_ how: FfiReplaced) -> BarPicture? {
            rewritten("Fix the grammar", "i cant come today", "I can’t come today.") {
                _ = $0.desk.replace()
                $0.desk.talkDone(done: .replaced(how: how), now: $0.now)
            }
        }
        func reminders(_ words: String, _ titles: [(String, String?)] = [("Do the laundry", nil), ("Call the dentist about the crown", "15:00"), ("Pay the dentist’s bill", nil)],
                       done: Bool? = nil, undone: Bool = false) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.now = AgendaSample.time(0, "9:41")
            sample.open = titles.map { title, clock in
                FfiOpenReminder(id: title, title: title, due: clock.map { AgendaSample.time(2, $0) }, wholeDay: clock == nil, repeats: title.contains("plants"))
            }
            sample.say(words, done.map { done in { _ in .reminderChanged(changed: done) } })
            if undone {
                _ = sample.desk.takeBack(id: titles[0].0)
                sample.desk.talkDone(done: .reminderChanged(changed: true), now: sample.now)
            }
            return sample.shownPicture()
        }
        func tool(_ server: String, _ tool: String, _ inputs: [(String, String)], says: String? = nil, clicks: Bool = false) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.say("Book the flight to Lisbon")
            let offer = FfiToolOffer(number: 1, server: server, tool: tool, inputs: inputs.map { .init(name: $0, value: $1) })
            _ = sample.desk.toolAsks(id: 1, offer: offer, now: sample.now)
            if let says { sample.say(says) }
            _ = sample.view()
            if clicks { _ = sample.desk.allowTool(number: 1, now: sample.now) }
            return sample.shownPicture()
        }
        func made(_ words: String) -> BarPicture? {
            let sample = HelperSample(nil)
            sample.now = AgendaSample.time(0, "9:41")
            sample.say(words) { _ in .reminded(id: "1") }
            return sample.shownPicture()
        }
        func brief(_ items: AgendaItems, _ words: String? = "Brief me", clock: String = "7:10", weather: FfiFound? = nil, reminders: Bool = true, waits: Int = 0) -> BarPicture? {
            let sample = HelperSample(waits > 0 ? "Studio Mac" : nil)
            (sample.choice.weatherPlace, sample.choice.reminders, sample.choice.brief) = (weather == nil ? nil : "Lisbon", reminders, words == nil)
            sample.agenda(clock, items)
            for thread in 0..<waits { sample.news("waiting", thread) }
            let done = weather.map { found in { (id: UInt64) in FfiTalkDone.looked(id: id, found: found) } }
            if let words {
                sample.say(words, done)
            } else {
                _ = sample.view()
                guard sample.desk.threads(now: sample.now).brief else { return nil }
                let order = sample.desk.brief(zone: FfiAgendaZone(offsets: [FfiAgendaOffset(since: 0, seconds: 0)], twelveHours: false), now: sample.now)
                if case .look(let id, _) = order, let done { sample.desk.talkDone(done: done(id), now: sample.now) }
            }
            return sample.shownPicture()
        }
        var dentist = AgendaSample.event(0, "10:00", "Dentist", place: "Harbour Street 4")
        dentist.travelMs = 25 * 60_000
        let morning = AgendaItems(events: [AgendaSample.event(0, "8:30", "Standup", call: true), dentist, AgendaSample.event(0, "13:00", "Lunch with Kim", place: "Corner Café")],
                                  reminders: [AgendaSample.reminder("17:00", "Call the bank"), AgendaSample.reminder(nil, "Pay rent")])
        let full = AgendaItems(events: (8..<18).map { AgendaSample.event(0, "\($0):00", "Interview \($0 - 7)") }, reminders: morning.reminders)
        let clear = FfiForecast.sample(now: AgendaSample.time(0, "7:00"))
        let note = "hey ada, sorry but i cant make it today becuase im sick. can we move to thursday? same time is ok for me"
        let nicer = "Hi Ada,\n\nI’m sorry, but I can’t make it today because I’m sick. Could we move to Thursday? The same time works for me.\n\nBest,\nKim"
        let trip = [("From", "Oslo"), ("To", "Lisbon"), ("Date", "2027-03-01"), ("Adults", "2")]
        // As much as a card shows.
        let letter = String((nicer + " " + nicer + " " + nicer).replacing("\n\n", with: " ").prefix(560))
        // The switch of the brief on the Buddy page.
        let client = MockEngineClient(), store = Store(client)
        store.section = .buddy
        store.update { ($0.helper.calendar, $0.helper.reminders, $0.helper.brief) = (true, true, true) }
        client.helper = HelperState(view: HelperSample(nil).view(), calendar: .granted, reminders: .granted)
        let size = CGSize(width: LayoutSize.window.width, height: 1400)
        try writePair(to: directory, name: "page", size: size) { Workspace().windowProof(size).onset(store).environment(\.appearsActive, true) }
        let long = (1...30).map { "\($0). A made-up line of a long list" }.joined(separator: "\n")
        try write([
            ("rewrite", [rewritten("Rewrite this nicer", note, nicer), rewritten("Make this shorter", note, "Sick today, sorry. Thursday, same time?"),
                         rewritten("Translate this to Spanish", "Good morning", "Buenos días", isEditable: false), rewritten("Turn this into a list", "a made-up list", long)]),
            ("rewrite-hints", [said("Make this shorter", reads: false), said("Make this shorter"), replaced(.yes), replaced(.moved)]),
            ("rewrite-chat", [inChat(rewritten("Rewrite this nicer", note, nicer)), inChat(replaced(.yes))]),
            ("tools", [tool("Flights", "Book flight", trip), tool("Flights", "Book flight", trip, says: "Yes"), tool("Flights", "Book flight", trip, clicks: true), tool("Notes", "Clear all", [])]),
            ("tools-long", [tool("Mail", "Send message", [("To", "ada@example.com"), ("Subject", "Thursday"), ("Body", letter)]),
                            tool("Travel", "Find a connection with every operator", [("Earliest departure date", "2027-03-01"), ("Latest arrival date", "2027-03-04"), ("Class", "economy")]),
                            inChat(tool("Flights", "Book flight", trip))]),
            ("brief", [brief(morning, weather: .weather(clear), waits: 1), brief(morning, nil, weather: .weather(clear)), brief(morning), brief(AgendaItems())]),
            ("brief-more", [brief(full, waits: 4), brief(AgendaItems(events: [dentist]), "What does my day look like?", clock: "9:40", weather: .failed(.offline), reminders: false), inChat(brief(morning, weather: .weather(clear)))]),
            ("reminders", [made("Remind me every Monday at 9 to take out the trash"), reminders("Check off the laundry", done: true),
                           reminders("Move the crown reminder to Friday at 3", done: true), reminders("Water the plants is done", [("Water the plants", "9:00")], done: true)]),
            ("reminders-hints", [reminders("Move the dentist reminder to Friday"), reminders("Check off the shopping"), reminders("Move the laundry reminder"),
                                 made("Remind me on the first Monday of every month to pay rent"), reminders("Check off the laundry", done: true, undone: true), reminders("Check off the laundry", done: false)]),
        ], to: directory)
    }

    private static func write(_ boards: [(String, [BarPicture?])], to directory: URL) throws {
        for (name, cards) in boards {
            for screen in [display, book] {
                let notch = screen.notch?.size
                try write(to: directory, name: name + (notch == nil ? "" : "-notch"), size: CGSize(width: 1304, height: 960), scheme: .dark) {
                    HStack(alignment: .top, spacing: Space.section) {
                        ForEach(0..<2, id: \.self) { column in
                            VStack(spacing: Space.section) {
                                ForEach(cards.indices.filter { $0 % 2 == column }, id: \.self) { index in
                                    if let bar = cards[index] {
                                        (notch.map { bar.around($0) } ?? bar).fixedSize().frame(width: DesignTokens.Bar.alertWide + Space.row, alignment: .top).padding(.bottom, Space.section)
                                            .background(Onset.canvas.padding(.top, notch?.height ?? Space.section)).background(Onset.inset)
                                    }
                                }
                                Spacer(minLength: 0)
                            }
                        }
                    }.padding(Space.section).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top).background(Onset.desktop)
                }
            }
        }
    }
}


/// Made-up requests to services, in the file that the engine reads them from.
@MainActor private enum SpendSample {
    static func pictures(_ asked: (String, AgendaItems) -> BarPicture?) throws -> [BarPicture?] {
        // Never beside the file of the person at this Mac.
        guard let home = ProcessInfo.processInfo.environment["INFLECT_HOME"], !home.isEmpty else { return [] }
        let file = URL(fileURLWithPath: home).appendingPathComponent("model-usage.jsonl")
        guard !FileManager.default.fileExists(atPath: file.path) else { return [] }
        defer { try? FileManager.default.removeItem(at: file) }
        let models = [("Buddy", "deepseek/deepseek-v4.1-flash-1214", 1), ("Dictation", "openai/gpt-6-luna", 3), ("Buddy", "example/a-model-with-a-rather-long-name", 9)]
        func write(_ days: Int) throws {
            let lines = (0..<days).flatMap { day in
                (0..<(2 + day * 7 % 5)).map { index in
                    let (reason, model, price) = models[(day + index) % models.count]
                    let input = 1_400 + 310 * ((day * 5 + index) % 7), output = 90 + 37 * index
                    let cost = (input * 270 + output * 1_100) * price
                    return #"{"at":\#(AgendaSample.time(-day, "\(7 + index):10")),"reason":"\#(reason)","service":"OpenRouter","model":"\#(model)","used":{"input":\#(input),"output":\#(output)},"cost":{"Told":{"0":\#(cost)}}}"#
                }
            }
            try (lines.joined(separator: "\n") + "\n").write(to: file, atomically: true, encoding: .utf8)
        }
        let items = AgendaItems(events: [], reminders: [])
        let none = asked("How much have we spent on AI?", items)
        try write(1)
        let first = asked("What do you cost me today?", items)
        try write(40)
        return [none, first] + ["How much have we spent on AI?", "How much have we spent on AI this past week?", "How much have we spent on AI since the beginning?", "How much AI spend by model this month?"].map { asked($0, items) }
    }
}
#endif
