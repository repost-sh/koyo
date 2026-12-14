import Foundation

/// A key read from or written to JSON as it is, for the objects of one key serde writes an enum
/// as, and for maps keyed by names.
struct AnyKey: CodingKey, Hashable {
    let stringValue: String
    var intValue: Int? { nil }

    init(_ name: String) { stringValue = name }
    init(stringValue: String) { self.stringValue = stringValue }
    init?(intValue: Int) { nil }
}

/// An enum as serde writes it by default (`koyo_phone.h`): a unit variant as its name in
/// snake_case, one with data as an object of one key, its name, holding the data.
enum Tagged {
    case unit(String)
    case data(String, KeyedDecodingContainer<AnyKey>)

    init(from decoder: any Decoder) throws {
        if let name = try? decoder.singleValueContainer().decode(String.self) {
            self = .unit(name)
            return
        }
        let container = try decoder.container(keyedBy: AnyKey.self)
        guard container.allKeys.count == 1, let key = container.allKeys.first else {
            throw DecodingError.dataCorrupted(
                .init(
                    codingPath: decoder.codingPath,
                    debugDescription:
                        "an enum is a name or an object of one key, not \(container.allKeys.map(\.stringValue))"
                )
            )
        }
        self = .data(key.stringValue, container)
    }

    var name: String {
        switch self {
        case .unit(let name), .data(let name, _): name
        }
    }

    /// The data of a variant that has some.
    package func value<T: Decodable>(_ type: T.Type = T.self) throws -> T {
        switch self {
        case .data(let name, let container):
            return try container.decode(T.self, forKey: AnyKey(name))
        case .unit(let name):
            throw DecodingError.typeMismatch(
                T.self,
                .init(
                    codingPath: [],
                    debugDescription: "\(name) has no data"
                )
            )
        }
    }

    /// The fields of a tuple variant, which serde writes as an array.
    func fields() throws -> any UnkeyedDecodingContainer {
        switch self {
        case .data(let name, let container):
            return try container.nestedUnkeyedContainer(forKey: AnyKey(name))
        case .unit(let name):
            throw DecodingError.typeMismatch(
                [String].self,
                .init(
                    codingPath: [],
                    debugDescription: "\(name) has no fields"
                )
            )
        }
    }

    /// The error for a variant this build doesn't know, naming it.
    func unknown(_ what: String) -> DecodingError {
        DecodingError.dataCorrupted(
            .init(codingPath: [], debugDescription: "no \(what) is called \(name)")
        )
    }
}

extension Encoder {
    /// Writes a variant with data as serde does: an object of one key, its name.
    func variant<T: Encodable>(_ name: String, _ data: T) throws {
        var container = container(keyedBy: AnyKey.self)
        try container.encode(data, forKey: AnyKey(name))
    }

    /// Writes a unit variant as serde does: its name.
    func variant(_ name: String) throws {
        var container = singleValueContainer()
        try container.encode(name)
    }
}
