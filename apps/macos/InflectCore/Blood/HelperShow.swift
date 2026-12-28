// What a card of Buddy shows below its title, made by blood/engine/helper/ask/show.blood, and what is fetched for it, see
// blood/engine/helper/ask/look.blood.

public enum FfiShow: Hashable, Sendable {
    case agenda(FfiShownAgenda)
    case weather(FfiShownWeather)
    case pictures(FfiShownPictures)
    case map(FfiShownMap)
    case shot(FfiShownShot)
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
        }
    }
}

public struct FfiShownAgenda: Hashable, Sendable, Codable {
    public var days: [FfiShownDay]

    public init(days: [FfiShownDay]) { self.days = days }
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

/// For `Engine.look`, but a map and a screenshot, which the app fetches itself.
public enum FfiLook: Hashable, Sendable {
    case weather(place: String)
    case pictures(subject: String, most: UInt64)
    /// `what` is empty for the place itself.
    case map(what: String, place: String)
    case shot(path: String)
}

extension FfiLook: Decodable {
    public init(from decoder: Decoder) throws {
        let it = try Variant(from: decoder)
        switch it.name {
        case "Weather": self = .weather(place: try it.field("place"))
        case "Pictures": self = .pictures(subject: try it.field("subject"), most: try it.field("most"))
        case "Map": self = .map(what: try it.field("what"), place: try it.field("place"))
        case "Shot": self = .shot(path: try it.field("path"))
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
        }
    }
}

public enum FfiTrouble: String, Sendable, Codable { case offline = "Offline", tooSlow = "TooSlow", failed = "Failed" }

public enum FfiFound: Hashable, Sendable {
    case weather(FfiForecast)
    case pictures([FfiFoundPicture])
    case map([FfiSpot])
    case shot(width: UInt64, height: UInt64)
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
