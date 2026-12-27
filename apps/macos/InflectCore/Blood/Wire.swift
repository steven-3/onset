// How a value looks between Swift and Blood: JSON as `std.Json` writes it. Fields have an underscore where Swift has a
// capital. A choice without a value is its name, one with fields is `{"Name":{…}}`, and one with a single nameless value
// is `{"Name":{"0":…}}` or `{"Name":…}`.
import Foundation

struct WireKey: CodingKey {
    let stringValue: String
    var intValue: Int? { nil }
    init(stringValue: String) { self.stringValue = stringValue }
    init?(intValue: Int) { nil }
}

/// The names of fields begin small, and those of choices with a capital, which stay as they are.
private func onTheWire(_ name: String) -> String {
    guard let first = name.utf8.first, first >= UInt8(ascii: "a") else { return name }
    var out = ""
    for letter in name.unicodeScalars {
        if letter.value >= 65, letter.value <= 90 {
            out.append("_")
            out.unicodeScalars.append(Unicode.Scalar(letter.value + 32)!)
        } else {
            out.unicodeScalars.append(letter)
        }
    }
    return out
}

func written<Value: Encodable>(_ value: Value) throws -> Data {
    let encoder = JSONEncoder()
    encoder.keyEncodingStrategy = .custom { path in WireKey(stringValue: onTheWire(path[path.count - 1].stringValue)) }
    return try encoder.encode(value)
}

func read<Value: Decodable>(_ json: Data) throws -> Value {
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    return try decoder.decode(Value.self, from: json)
}

/// A choice while it is read.
struct Variant {
    let name: String
    private let decoder: Decoder
    private let fields: KeyedDecodingContainer<WireKey>?
    private let outer: KeyedDecodingContainer<WireKey>?

    init(from decoder: Decoder) throws {
        self.decoder = decoder
        if let plain = try? decoder.singleValueContainer().decode(String.self) {
            (name, fields, outer) = (plain, nil, nil)
            return
        }
        let outer = try decoder.container(keyedBy: WireKey.self)
        guard let key = outer.allKeys.first else {
            throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "a choice without a name"))
        }
        name = key.stringValue
        self.outer = outer
        fields = try? outer.nestedContainer(keyedBy: WireKey.self, forKey: key)
    }

    /// The name is in the field `tag`, beside the others.
    init(from decoder: Decoder, tag: String) throws {
        self.decoder = decoder
        let all = try decoder.container(keyedBy: WireKey.self)
        (name, fields, outer) = (try all.decode(String.self, forKey: WireKey(stringValue: tag)), all, nil)
    }

    func field<Value: Decodable>(_ name: String) throws -> Value {
        guard let fields else { throw unknown }
        return try fields.decode(Value.self, forKey: WireKey(stringValue: name))
    }

    func maybe<Value: Decodable>(_ name: String) throws -> Value? {
        try fields?.decodeIfPresent(Value.self, forKey: WireKey(stringValue: name))
    }

    /// What stands right behind the name.
    func value<Value: Decodable>() throws -> Value {
        guard let outer else { throw unknown }
        return try outer.decode(Value.self, forKey: WireKey(stringValue: name))
    }

    var unknown: DecodingError {
        .dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "nobody knows the choice \(name)"))
    }
}

extension Encoder {
    func plain(_ name: String) throws {
        var it = singleValueContainer()
        try it.encode(name)
    }

    func value<Value: Encodable>(_ name: String, _ value: Value) throws {
        var it = container(keyedBy: WireKey.self)
        try it.encode(value, forKey: WireKey(stringValue: name))
    }

    func variant(_ name: String, _ write: (inout KeyedEncodingContainer<WireKey>) throws -> Void) throws {
        var it = container(keyedBy: WireKey.self)
        var fields = it.nestedContainer(keyedBy: WireKey.self, forKey: WireKey(stringValue: name))
        try write(&fields)
    }
}

extension KeyedEncodingContainer<WireKey> {
    /// `nil` is written too.
    mutating func put<Value: Encodable>(_ name: String, _ value: Value) throws {
        try encode(value, forKey: WireKey(stringValue: name))
    }
}
