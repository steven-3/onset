#if BEHAVIOR || WALKTHROUGH
import InflectCore
import SwiftUI

extension HelperSample {
    /// The card on the screen, with what it shows.
    func shownPicture(_ images: [String: CGImage] = [:]) -> BarPicture? {
        guard let alert = view().alert else { return nil }
        return BarPicture(.alert(alert), threads: ThreadExtras(desk.threads(now: now), beside: alert, images: images))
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
        let boards: [(String, [BarPicture?])] = [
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
        func inChat(_ bar: BarPicture?) -> BarPicture? {
            bar?.frame.layers.last.map { BarPicture($0.face.state, levels: Array(BarPicture.voice[9...13]), threads: $0.face.threads, chat: true) }
        }
        // What the Buddy page says about it.
        let client = MockEngineClient()
        (client.settings.helper.talk, client.settings.helper.weatherPlace) = (true, "Lisbon")
        let store = Store(client)
        try writePair(to: directory, name: "page", size: CGSize(width: 760, height: 260)) {
            ShownGroup().padding(Space.section).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top).background(Onset.canvas).onset(store)
        }
        for (name, cards) in boards {
            for screen in [display, book] {
                let notch = screen.notch?.size
                try write(to: directory, name: name + (notch == nil ? "" : "-notch"), size: CGSize(width: 1104, height: 960), scheme: .dark) {
                    HStack(alignment: .top, spacing: Space.section) {
                        ForEach(0..<2, id: \.self) { column in
                            VStack(spacing: Space.section) {
                                ForEach(cards.indices.filter { $0 % 2 == column }, id: \.self) { index in
                                    if let bar = cards[index] {
                                        (notch.map { bar.around($0) } ?? bar).fixedSize().frame(width: 508, alignment: .top).padding(.bottom, Space.section)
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
#endif
