// What a card of Buddy shows below its title, made by blood/engine/helper/ask/show.blood, and what is fetched for it, see
// blood/engine/helper/ask/look.blood.

public enum FfiShow: Hashable, Sendable {
    case agenda(FfiShownAgenda)
    case weather(FfiShownWeather)
    case pictures(FfiShownPictures)
    case map(FfiShownMap)
    case shot(FfiShownShot)
    case dictations(FfiShownDictations)
    case mac(FfiShownMac)
    case brief(FfiShownBrief)
    case board(FfiShownBoard)
    case files(FfiShownFiles)
}

extension FfiShow: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Agenda": self = .agenda(try it.field("0"))
        case "Weather": self = .weather(try it.field("0"))
        case "Pictures": self = .pictures(try it.field("0"))
        case "Map": self = .map(try it.field("0"))
        case "Shot": self = .shot(try it.field("0"))
        case "Dictations": self = .dictations(try it.field("0"))
        case "Mac": self = .mac(try it.field("0"))
        case "Brief": self = .brief(try it.field("0"))
        case "Board": self = .board(try it.field("0"))
        case "Files": self = .files(try it.field("0"))
        default: throw it.unknown
        }
    }
}

extension FfiShow: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .agenda(let it): try encoder.variant("Agenda") { try $0.put("0", it) }
        case .weather(let it): try encoder.variant("Weather") { try $0.put("0", it) }
        case .pictures(let it): try encoder.variant("Pictures") { try $0.put("0", it) }
        case .map(let it): try encoder.variant("Map") { try $0.put("0", it) }
        case .shot(let it): try encoder.variant("Shot") { try $0.put("0", it) }
        case .dictations(let it): try encoder.variant("Dictations") { try $0.put("0", it) }
        case .mac(let it): try encoder.variant("Mac") { try $0.put("0", it) }
        case .brief(let it): try encoder.variant("Brief") { try $0.put("0", it) }
        case .board(let it): try encoder.variant("Board") { try $0.put("0", it) }
        case .files(let it): try encoder.variant("Files") { try $0.put("0", it) }
        }
    }
}

public struct FfiShownAgenda: Hashable, Sendable, Codable {
    public enum Layout: String, Sendable, Codable { case list = "List", columns = "Columns" }
    public var days: [FfiShownDay]
    /// The days stand below each other, or beside each other.
    public var layout: Layout
    /// A click picks one of them, and opens none: `FfiHelperDesk.pick`.
    public var picks: Bool

    public init(days: [FfiShownDay], layout: Layout = .list, picks: Bool = false) { (self.days, self.layout, self.picks) = (days, layout, picks) }
}

public struct FfiShownDay: Hashable, Sendable, Codable {
    /// "Mon". Empty for a single day, which the title names.
    public var name: String
    public var number: String
    public var isToday: Bool
    /// "today, Monday, December 29"
    public var label: String
    public var events: [FfiShownEvent]
    /// Below the events: how many more there are, or that there are none.
    public var note: String
}

public struct FfiShownEvent: Hashable, Sendable, Codable {
    public var when: String
    public var title: String
    /// Opens the event, or the reminder.
    public var id: String
    public var isReminder: Bool
    public var isWholeDay: Bool
    /// `id` is one of the threads.
    public var isThread: Bool
}

/// The day in the morning.
public struct FfiShownBrief: Hashable, Sendable, Codable {
    /// Of the place where the user asked for it last. It comes a little later than the rest.
    public var weather: FfiShownNow?
    public var agenda: FfiShownAgenda
}

public struct FfiShownNow: Hashable, Sendable, Codable {
    public var sky: FfiSky
    public var isDay: Bool
    public var temperature: String
    /// "Partly cloudy. 12° to 19°."
    public var words: String
    public var place: String
    /// The link that the service asks for.
    public var credit: String
    public var creditUrl: String
}

public enum FfiSky: String, Sendable, Codable {
    case clear = "Clear", partlyCloudy = "PartlyCloudy", cloudy = "Cloudy", fog = "Fog", rain = "Rain", snow = "Snow", thunder = "Thunder"
}

/// Temperatures are "17°". 0 is the lowest that is shown and 1 the highest.
public struct FfiShownWeather: Hashable, Sendable, Codable {
    public var sky: FfiSky
    public var isDay: Bool
    /// Empty for several days, which have no hours either.
    public var temperature: String
    public var hours: [FfiShownHour]
    public var days: [FfiShownWeatherDay]
    /// The link that the service asks for.
    public var credit: String
    public var creditUrl: String
}

public struct FfiShownHour: Hashable, Sendable, Codable {
    public var when: String
    public var temperature: String
    public var height: Double
    public var sky: FfiSky
    public var isDay: Bool
    /// "80%", or empty.
    public var rain: String
    public var label: String
}

public struct FfiShownWeatherDay: Hashable, Sendable, Codable {
    public var name: String
    public var sky: FfiSky
    public var high: String
    public var low: String
    public var from: Double
    public var to: Double
    public var rain: String
    /// It was asked about.
    public var isMeant: Bool
    public var label: String
}

public struct FfiShownPictures: Hashable, Sendable, Codable {
    public var all: [FfiShownPicture]
    /// Where they are from.
    public var source: String
}

public struct FfiShownPicture: Hashable, Sendable, Codable {
    public var title: String
    /// For `Engine.picture`.
    public var image: String
    public var width: UInt64
    public var height: UInt64
    public var by: String
    public var licence: String
    /// Both and the source.
    public var credit: String
    /// The page that a click opens.
    public var url: String
    public var label: String
}

/// `x` and `y` count from the top left corner of the picture to 1.
public struct FfiShownMap: Hashable, Sendable, Codable {
    public struct Place: Hashable, Sendable, Codable {
        public var name: String
        public var address: String
        public var x: Double
        public var y: Double
        public var url: String
        public var label: String
    }
    public var places: [Place]
    public var url: String
    public var label: String
}

/// The last screenshot that Onset took.
public struct FfiShownShot: Hashable, Sendable, Codable {
    public var path: String
    public var name: String
    public var width: UInt64
    public var height: UInt64
    public var label: String
}

/// What the user dictated before, from History on this Mac.
public struct FfiShownDictations: Hashable, Sendable, Codable {
    public struct Dictation: Hashable, Sendable, Codable {
        public struct Piece: Hashable, Sendable, Codable {
            public var text: String
            /// It was looked for.
            public var isFound: Bool
        }
        public var when: String
        public var app: String
        /// The words around those that were looked for.
        public var pieces: [Piece]
        /// All of it, for the clipboard.
        public var text: String
        public var label: String
    }
    public var all: [Dictation]
}

/// Files of this Mac that fit, to pick one from.
public struct FfiShownFiles: Hashable, Sendable, Codable {
    public struct Row: Hashable, Sendable, Codable {
        /// For `FfiHelperDesk.pickRow`.
        public var id: UInt64
        public var name: String
        public var folder: String
        public var day: String
        public var label: String
        /// Of the sign that shows it in the Finder.
        public var showLabel: String
    }
    public var rows: [Row]
    /// "3 more", or empty.
    public var note: String
}

/// How this Mac is, as bars.
public struct FfiShownMac: Hashable, Sendable, Codable {
    public enum Of: String, Sendable, Codable { case battery = "Battery", storage = "Storage", volume = "Volume" }
    public struct Gauge: Hashable, Sendable, Codable {
        public var of: Of
        /// Both are empty when the title of the card says it.
        public var name: String
        public var value: String
        /// From 0 to 1.
        public var part: Double
        public var label: String
    }
    public var gauges: [Gauge]
}

/// For `Engine.look`, but a map, a screenshot and the state of the Mac, which the app fetches itself.
public enum FfiLook: Hashable, Sendable {
    case weather(place: String)
    case pictures(subject: String, most: UInt64)
    /// `what` is empty for the place itself.
    case map(what: String, place: String)
    case shot(path: String)
    case dictations(FfiRecall)
    case mac(FfiMacPart)
}

extension FfiLook: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Weather": self = .weather(place: try it.field("place"))
        case "Pictures": self = .pictures(subject: try it.field("subject"), most: try it.field("most"))
        case "Map": self = .map(what: try it.field("what"), place: try it.field("place"))
        case "Shot": self = .shot(path: try it.field("path"))
        case "Dictations": self = .dictations(try it.field("0"))
        case "Mac": self = .mac(try it.field("0"))
        default: throw it.unknown
        }
    }
}

extension FfiLook: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .weather(let place): try encoder.variant("Weather") { try $0.put("place", place) }
        case let .pictures(subject, most): try encoder.variant("Pictures") { try $0.put("subject", subject); try $0.put("most", most) }
        case let .map(what, place): try encoder.variant("Map") { try $0.put("what", what); try $0.put("place", place) }
        case .shot(let path): try encoder.variant("Shot") { try $0.put("path", path) }
        case .dictations(let it): try encoder.variant("Dictations") { try $0.put("0", it) }
        case .mac(let part): try encoder.variant("Mac") { try $0.put("0", part) }
        }
    }
}

/// What to look for in History. The engine made it and reads it again.
public struct FfiRecall: Hashable, Sendable, Codable {
    public var about: String
    public var stems: [String]
    public var from: UInt64
    public var until: UInt64
    public var when: String
    public var isLast: Bool
    /// What is found goes to the clipboard at once.
    public var copies: Bool
}

public struct FfiMemory: Hashable, Sendable, Codable {
    public struct Dictation: Hashable, Sendable, Codable {
        public var text: String
        public var at: UInt64
        public var app: String
        public init(text: String, at: UInt64, app: String) { (self.text, self.at, self.app) = (text, at, app) }
    }
    /// History is on.
    public var isOn: Bool
    public var all: [Dictation]
    public var hasMore: Bool
    public var isHidden: Bool
    public var isCopied: Bool

    public init(isOn: Bool = true, all: [Dictation] = [], hasMore: Bool = false, isHidden: Bool = false, isCopied: Bool = false) {
        (self.isOn, self.all, self.hasMore, self.isHidden, self.isCopied) = (isOn, all, hasMore, isHidden, isCopied)
    }
}

public enum FfiMacPart: String, Sendable, Codable { case battery = "Battery", storage = "Storage", volume = "Volume", all = "All" }

public struct FfiBattery: Hashable, Sendable, Codable {
    public var percent: UInt64
    public var isPluggedIn: Bool
    public var isCharging: Bool
    /// Until it is empty, or full while it is charged.
    public var minutes: UInt64?
    public init(percent: UInt64, isPluggedIn: Bool, isCharging: Bool, minutes: UInt64?) {
        (self.percent, self.isPluggedIn, self.isCharging, self.minutes) = (percent, isPluggedIn, isCharging, minutes)
    }
}

public struct FfiStorage: Hashable, Sendable, Codable {
    public var free: UInt64
    public var all: UInt64
    public init(free: UInt64, all: UInt64) { (self.free, self.all) = (free, all) }
}

public struct FfiVolume: Hashable, Sendable, Codable {
    public var percent: UInt64
    public var isMuted: Bool
    public init(percent: UInt64, isMuted: Bool) { (self.percent, self.isMuted) = (percent, isMuted) }
}

public struct FfiMacState: Hashable, Sendable, Codable {
    public var battery: FfiBattery?
    public var storage: FfiStorage?
    public var volume: FfiVolume?
    public init(battery: FfiBattery? = nil, storage: FfiStorage? = nil, volume: FfiVolume? = nil) { (self.battery, self.storage, self.volume) = (battery, storage, volume) }
}

/// `to` goes before `by`. What is nil stays as it is.
public struct FfiTurn: Hashable, Sendable, Codable {
    public var to: UInt64?
    public var by: Int64
    public var isMuted: Bool?
    public init(to: UInt64? = nil, by: Int64 = 0, isMuted: Bool? = nil) { (self.to, self.by, self.isMuted) = (to, by, isMuted) }
}

public enum FfiPlay: String, Sendable, Codable { case play = "Play", pause = "Pause", next = "Next", previous = "Previous" }

/// What came of it.
public enum FfiPlayed: Hashable, Sendable {
    case done(play: FfiPlay, title: String, by: String)
    case notOpen
    case silent
    case refused(app: String)
    case failed(app: String)
    case noApp(app: String)
    /// The app has the song in its search now.
    case searched(app: String)
}

extension FfiPlayed: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Done": self = .done(play: try it.field("play"), title: try it.field("title"), by: try it.field("by"))
        case "NotOpen": self = .notOpen
        case "Silent": self = .silent
        case "Refused": self = .refused(app: try it.field("app"))
        case "Failed": self = .failed(app: try it.field("app"))
        case "NoApp": self = .noApp(app: try it.field("app"))
        case "Searched": self = .searched(app: try it.field("app"))
        default: throw it.unknown
        }
    }
}

extension FfiPlayed: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case let .done(play, title, by): try encoder.variant("Done") { try $0.put("play", play); try $0.put("title", title); try $0.put("by", by) }
        case .notOpen: try encoder.plain("NotOpen")
        case .silent: try encoder.plain("Silent")
        case .refused(let app): try encoder.variant("Refused") { try $0.put("app", app) }
        case .failed(let app): try encoder.variant("Failed") { try $0.put("app", app) }
        case .noApp(let app): try encoder.variant("NoApp") { try $0.put("app", app) }
        case .searched(let app): try encoder.variant("Searched") { try $0.put("app", app) }
        }
    }
}

/// One song. `app` is "Spotify", "Music" or empty for the one that is there, and `track` the id that Spotify has for it.
public struct FfiSong: Hashable, Sendable, Codable {
    public var title: String
    public var by: String
    public var app: String
    public var track: String
    /// There is no link to come any more.
    public var isLookedUp: Bool
    /// How many that fit were the wrong ones.
    public var skips: UInt64
    public init(title: String, by: String = "", app: String = "", track: String = "", isLookedUp: Bool = false, skips: UInt64 = 0) {
        (self.title, self.by, self.app, self.track, self.isLookedUp, self.skips) = (title, by, app, track, isLookedUp, skips)
    }
}

/// Where a window goes.
public enum FfiWindowPlace: Hashable, Sendable {
    case center, left, right, top, bottom, topLeft, topRight, bottomLeft, bottomRight, full, nextScreen
    /// About as wide as it is, with sides like these.
    case ratio(wide: UInt64, high: UInt64)
    case size(wide: UInt64, high: UInt64)
    case scale(percent: UInt64)
    /// Where the last one was before.
    case back

    static let plain: [String: FfiWindowPlace] = [
        "Center": .center, "Left": .left, "Right": .right, "Top": .top, "Bottom": .bottom, "TopLeft": .topLeft, "TopRight": .topRight,
        "BottomLeft": .bottomLeft, "BottomRight": .bottomRight, "Full": .full, "NextScreen": .nextScreen, "Back": .back,
    ]
}

extension FfiWindowPlace: Codable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Ratio": self = .ratio(wide: try it.field("wide"), high: try it.field("high"))
        case "Size": self = .size(wide: try it.field("wide"), high: try it.field("high"))
        case "Scale": self = .scale(percent: try it.field("percent"))
        default:
            guard let place = Self.plain[it.name] else { throw it.unknown }
            self = place
        }
    }

    public func encode(to encoder: Encoder) throws {
        switch self {
        case let .ratio(wide, high): try encoder.variant("Ratio") { try $0.put("wide", wide); try $0.put("high", high) }
        case let .size(wide, high): try encoder.variant("Size") { try $0.put("wide", wide); try $0.put("high", high) }
        case .scale(let percent): try encoder.variant("Scale") { try $0.put("percent", percent) }
        default: try encoder.plain(Self.plain.first { $0.value == self }?.key ?? "Center")
        }
    }
}

public enum FfiArranged: Hashable, Sendable {
    /// The size is what the window has now.
    case done(to: FfiWindowPlace, app: String, wide: UInt64, high: UInt64)
    case noWindow
    case oneScreen
    case notOpen(app: String)
    case failed(app: String)
}

extension FfiArranged: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Done": self = .done(to: try it.field("to"), app: try it.field("app"), wide: try it.field("wide"), high: try it.field("high"))
        case "NoWindow": self = .noWindow
        case "OneScreen": self = .oneScreen
        case "NotOpen": self = .notOpen(app: try it.field("app"))
        case "Failed": self = .failed(app: try it.field("app"))
        default: throw it.unknown
        }
    }
}

extension FfiArranged: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case let .done(to, app, wide, high): try encoder.variant("Done") { try $0.put("to", to); try $0.put("app", app); try $0.put("wide", wide); try $0.put("high", high) }
        case .noWindow: try encoder.plain("NoWindow")
        case .oneScreen: try encoder.plain("OneScreen")
        case .notOpen(let app): try encoder.variant("NotOpen") { try $0.put("app", app) }
        case .failed(let app): try encoder.variant("Failed") { try $0.put("app", app) }
        }
    }
}

public enum FfiTrouble: String, Sendable, Codable { case offline = "Offline", tooSlow = "TooSlow", failed = "Failed" }

public enum FfiFound: Hashable, Sendable {
    case weather(FfiForecast)
    case pictures([FfiFoundPicture])
    case map([FfiSpot])
    case shot(width: UInt64, height: UInt64)
    case dictations(FfiMemory)
    case mac(FfiMacState)
    case nothing
    case failed(FfiTrouble)
}

extension FfiFound: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Weather": self = .weather(try it.field("0"))
        case "Pictures": self = .pictures(try it.field("0"))
        case "Map": self = .map(try it.field("0"))
        case "Shot": self = .shot(width: try it.field("width"), height: try it.field("height"))
        case "Dictations": self = .dictations(try it.field("0"))
        case "Mac": self = .mac(try it.field("0"))
        case "Nothing": self = .nothing
        case "Failed": self = .failed(try it.field("0"))
        default: throw it.unknown
        }
    }
}

extension FfiFound: Encodable {
    public func encode(to encoder: Encoder) throws {
        switch self {
        case .weather(let it): try encoder.variant("Weather") { try $0.put("0", it) }
        case .pictures(let all): try encoder.variant("Pictures") { try $0.put("0", all) }
        case .map(let all): try encoder.variant("Map") { try $0.put("0", all) }
        case let .shot(width, height): try encoder.variant("Shot") { try $0.put("width", width); try $0.put("height", height) }
        case .dictations(let it): try encoder.variant("Dictations") { try $0.put("0", it) }
        case .mac(let it): try encoder.variant("Mac") { try $0.put("0", it) }
        case .nothing: try encoder.plain("Nothing")
        case .failed(let why): try encoder.variant("Failed") { try $0.put("0", why) }
        }
    }
}

/// A place that the maps found, and where it is on their picture.
public struct FfiSpot: Hashable, Sendable, Codable {
    public var name: String
    public var address: String
    public var latitude: Double
    public var longitude: Double
    public var x: Double
    public var y: Double

    public init(name: String, address: String, latitude: Double, longitude: Double, x: Double, y: Double) {
        (self.name, self.address, self.latitude, self.longitude, self.x, self.y) = (name, address, latitude, longitude, x, y)
    }
}

/// A page of Wikipedia with its picture. `image` is for `Engine.picture`.
public struct FfiFoundPicture: Hashable, Sendable, Codable {
    public var title: String
    public var about: String
    public var url: String
    public var image: String
    public var width: UInt64
    public var height: UInt64
    public var by: String
    public var licence: String

    public init(title: String, about: String, url: String, image: String, width: UInt64, height: UInt64, by: String, licence: String) {
        (self.title, self.about, self.url, self.image, self.width, self.height, self.by, self.licence) = (title, about, url, image, width, height, by, licence)
    }
}

/// What the service said, for the desk.
public struct FfiForecast: Hashable, Sendable, Codable {
    public struct Now: Hashable, Sendable, Codable {
        public var at: Int64
        public var temperature: Double
        public var code: UInt64
        public var isDay: Bool
        public init(at: Int64, temperature: Double, code: UInt64, isDay: Bool) {
            (self.at, self.temperature, self.code, self.isDay) = (at, temperature, code, isDay)
        }
    }
    public struct Hour: Hashable, Sendable, Codable {
        public var at: Int64
        public var temperature: Double
        public var rain: UInt64
        public var code: UInt64
        public var isDay: Bool
        public init(at: Int64, temperature: Double, rain: UInt64, code: UInt64, isDay: Bool) {
            (self.at, self.temperature, self.rain, self.code, self.isDay) = (at, temperature, rain, code, isDay)
        }
    }
    public struct Day: Hashable, Sendable, Codable {
        public var at: Int64
        public var code: UInt64
        public var high: Double
        public var low: Double
        public var rain: UInt64
        public init(at: Int64, code: UInt64, high: Double, low: Double, rain: UInt64) {
            (self.at, self.code, self.high, self.low, self.rain) = (at, code, high, low, rain)
        }
    }
    public var place: String
    public var country: String
    /// Seconds east of Greenwich.
    public var offset: Int64
    public var now: Now
    public var hours: [Hour]
    public var days: [Day]

    public init(place: String, country: String, offset: Int64, now: Now, hours: [Hour], days: [Day]) {
        (self.place, self.country, self.offset, self.now, self.hours, self.days) = (place, country, offset, now, hours, days)
    }
}

/// A small picture that a model filled in, see blood/engine/helper/ask/board.blood. All of it was cut and tidied there.
public struct FfiShownBoard: Hashable, Sendable, Codable {
    public struct Block: Hashable, Sendable, Codable {
        public var shape: Shape
        /// A quiet line below it.
        public var note: String
    }
    public enum Shape: Hashable, Sendable {
        case numbers([Item]), rows([Item]), table(Table), bars([Bar]), line([Point]), steps([Step]), compare([Side]), checks([Check])
        // What a model puts together, see blood/engine/helper/ask/widget.blood.
        case group(Group), chart(Chart), pie([Slice]), rings([Ring]), month(Month), week(Week), heat(Heat), text(Text), tags([String]), rule
    }
    public enum Size: String, Sendable, Codable { case large = "Large" }
    public struct Group: Hashable, Sendable, Codable {
        public enum Flow: String, Sendable, Codable { case row = "Row", column = "Column", grid = "Grid" }
        public var flow: Flow
        public var parts: [Block]
    }
    public struct Chart: Hashable, Sendable, Codable {
        public enum Kind: String, Sendable, Codable { case columns = "Columns", stacked = "Stacked", lines = "Lines" }
        public struct Series: Hashable, Sendable, Codable {
            public var name: String
            /// Empty where nothing is known.
            public var values: [String]
            /// From 0 to 1.
            public var heights: [Double]
        }
        public var kind: Kind
        /// As many as each series has values.
        public var labels: [String]
        public var series: [Series]
        /// Of stacked bars, or nil.
        public var totals: [String]?
    }
    public struct Slice: Hashable, Sendable, Codable {
        public var label: String
        public var value: String
        /// Empty when the value says it.
        public var percent: String
        public var share: Double
    }
    public struct Ring: Hashable, Sendable, Codable {
        public var label: String
        public var value: String
        public var goal: String
        public var share: Double
    }
    public struct Month: Hashable, Sendable, Codable {
        public struct Mark: Hashable, Sendable, Codable {
            public var from: Int
            public var to: Int
            public var label: String
        }
        public var name: String
        /// The empty days before the first.
        public var before: Int
        public var days: Int
        public var marks: [Mark]
        public var weekdays: [String]
    }
    public struct Week: Hashable, Sendable, Codable {
        public struct Slot: Hashable, Sendable, Codable {
            public var day: Int
            /// In minutes of the day.
            public var start: Int
            public var end: Int
            public var label: String
            public var time: String
            /// Which one it is of those beside each other.
            public var lane: Int
            public var lanes: Int
        }
        public var days: [String]
        public var from: Int
        public var to: Int
        public var slots: [Slot]
    }
    public struct Heat: Hashable, Sendable, Codable {
        public struct Row: Hashable, Sendable, Codable {
            public var label: String
            /// From 0 to 1, and below 0 where there is no cell.
            public var cells: [Double]
        }
        public var columns: [String]
        public var rows: [Row]
        /// Empty when a cell only says yes or no.
        public var highest: String
        public var isByDay: Bool
    }
    public struct Text: Hashable, Sendable, Codable {
        public enum Role: String, Sendable, Codable { case title = "Title", big = "Big", body = "Body", quiet = "Quiet" }
        public var text: String
        public var role: Role
        public var isAccent: Bool
        /// The name of an SF Symbol.
        public var icon: String?
    }
    public enum Trend: String, Sendable, Codable { case up = "Up", down = "Down" }
    public struct Item: Hashable, Sendable, Codable {
        public var label: String
        public var value: String
        public var note: String
        public var isPicked: Bool
        /// The way that the note says it went.
        public var trend: Trend?
        /// The name of an SF Symbol.
        public var icon: String?
    }
    public struct Table: Hashable, Sendable, Codable {
        public struct Head: Hashable, Sendable, Codable {
            public var name: String
            /// Its cells stand at the right.
            public var isAmount: Bool
        }
        public struct Row: Hashable, Sendable, Codable {
            /// As many as there are heads.
            public var cells: [String]
            public var isPicked: Bool
        }
        public var heads: [Head]
        public var rows: [Row]
    }
    public struct Bar: Hashable, Sendable, Codable {
        public var label: String
        public var value: String
        /// Of the longest one, from 0 to 1.
        public var share: Double
        public var isPicked: Bool
    }
    public struct Point: Hashable, Sendable, Codable {
        public var label: String
        public var value: String
        /// 0 is the lowest and 1 the highest.
        public var height: Double
    }
    public struct Step: Hashable, Sendable, Codable {
        public enum State: String, Sendable, Codable { case done = "Done", now = "Now", next = "Next" }
        public var label: String
        public var when: String
        public var note: String
        public var state: State
    }
    public struct Side: Hashable, Sendable, Codable {
        public var label: String
        public var value: String
        public var points: [String]
        public var isPicked: Bool
    }
    public struct Check: Hashable, Sendable, Codable {
        public var label: String
        public var isDone: Bool
    }
    /// Empty when there is none.
    public var title: String
    public var blocks: [Block]
    /// All of it in words.
    public var label: String
    public var size: Size?
    /// How many parts there was no room for.
    public var left: Int?
}

extension FfiShownBoard.Shape: Codable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Numbers": self = .numbers(try it.field("0"))
        case "Rows": self = .rows(try it.field("0"))
        case "Table": self = .table(try it.field("0"))
        case "Bars": self = .bars(try it.field("0"))
        case "Line": self = .line(try it.field("0"))
        case "Steps": self = .steps(try it.field("0"))
        case "Compare": self = .compare(try it.field("0"))
        case "Checks": self = .checks(try it.field("0"))
        case "Group": self = .group(try it.field("0"))
        case "Chart": self = .chart(try it.field("0"))
        case "Pie": self = .pie(try it.field("0"))
        case "Rings": self = .rings(try it.field("0"))
        case "Month": self = .month(try it.field("0"))
        case "Week": self = .week(try it.field("0"))
        case "Heat": self = .heat(try it.field("0"))
        case "Text": self = .text(try it.field("0"))
        case "Tags": self = .tags(try it.field("0"))
        case "Rule": self = .rule
        default: throw it.unknown
        }
    }

    public func encode(to encoder: Encoder) throws {
        switch self {
        case .numbers(let it): try encoder.variant("Numbers") { try $0.put("0", it) }
        case .rows(let it): try encoder.variant("Rows") { try $0.put("0", it) }
        case .table(let it): try encoder.variant("Table") { try $0.put("0", it) }
        case .bars(let it): try encoder.variant("Bars") { try $0.put("0", it) }
        case .line(let it): try encoder.variant("Line") { try $0.put("0", it) }
        case .steps(let it): try encoder.variant("Steps") { try $0.put("0", it) }
        case .compare(let it): try encoder.variant("Compare") { try $0.put("0", it) }
        case .checks(let it): try encoder.variant("Checks") { try $0.put("0", it) }
        case .group(let it): try encoder.variant("Group") { try $0.put("0", it) }
        case .chart(let it): try encoder.variant("Chart") { try $0.put("0", it) }
        case .pie(let it): try encoder.variant("Pie") { try $0.put("0", it) }
        case .rings(let it): try encoder.variant("Rings") { try $0.put("0", it) }
        case .month(let it): try encoder.variant("Month") { try $0.put("0", it) }
        case .week(let it): try encoder.variant("Week") { try $0.put("0", it) }
        case .heat(let it): try encoder.variant("Heat") { try $0.put("0", it) }
        case .text(let it): try encoder.variant("Text") { try $0.put("0", it) }
        case .tags(let it): try encoder.variant("Tags") { try $0.put("0", it) }
        case .rule: try encoder.plain("Rule")
        }
    }
}
