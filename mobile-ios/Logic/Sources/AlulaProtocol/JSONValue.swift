import Foundation

/// JSON as it is, before anyone knows what it means. Kotlin's `JsonElement`.
public enum JSONValue: Equatable, Sendable {
    case null
    case bool(Bool)
    case number(Double)
    case string(String)
    case array([JSONValue])
    case object([String: JSONValue])
}

extension JSONValue: Codable {
    public init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        // The most common first: every wrong guess costs an error.
        if let value = try? container.decode(String.self) {
            self = .string(value)
        } else if let value = try? container.decode([String: JSONValue].self) {
            self = .object(value)
        } else if let value = try? container.decode([JSONValue].self) {
            self = .array(value)
        } else if let value = try? container.decode(Bool.self) {
            self = .bool(value)
        } else if let value = try? container.decode(Double.self) {
            self = .number(value)
        } else if container.decodeNil() {
            self = .null
        } else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "Not JSON")
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .null: try container.encodeNil()
        case .bool(let value): try container.encode(value)
        case .number(let value):
            // The computer reads whole numbers and would not take 1.0 for one.
            if let whole = Int64(exactly: value) { try container.encode(whole) } else { try container.encode(value) }
        case .string(let value): try container.encode(value)
        case .array(let value): try container.encode(value)
        case .object(let value): try container.encode(value)
        }
    }
}

/// Throws `ProtocolError.notJson` for anything but UTF-8 with JSON in it. Unlike on Android, a comma
/// before a closing bracket gets through: Foundation allows it, and it changes nothing.
public func parseJson(_ bytes: [UInt8]) throws(ProtocolError) -> JSONValue {
    // JSONDecoder alone would also take UTF-16.
    guard String(bytes: bytes, encoding: .utf8) != nil,
          let value = try? JSONDecoder().decode(JSONValue.self, from: Data(bytes))
    else { throw .notJson }
    return value
}

public func writeJson(_ value: JSONValue) -> [UInt8] {
    let encoder = JSONEncoder()
    encoder.outputFormatting = .withoutEscapingSlashes
    guard let data = try? encoder.encode(value) else { preconditionFailure("Only infinite numbers cannot be written") }
    return [UInt8](data)
}

/// Reading without ever failing: what is missing or of another type becomes a plain default.
public extension JSONValue? {
    var fields: [String: JSONValue] { fieldsOrNil ?? [:] }

    var fieldsOrNil: [String: JSONValue]? {
        if case .object(let value) = self { value } else { nil }
    }

    var list: [JSONValue] {
        if case .array(let value) = self { value } else { [] }
    }

    var text: String { textOrNil ?? "" }

    var textOrNil: String? {
        if case .string(let value) = self { value } else { nil }
    }

    var flag: Bool { self == .bool(true) }

    /// Nil also beyond the 53 bits that every JSON implementation keeps exact.
    var numberOrNil: Int64? {
        guard case .number(let value) = self, abs(value) <= 9_007_199_254_740_992 else { return nil }
        return Int64(value)
    }

    var count: Int64 { numberOrNil ?? 0 }
}
