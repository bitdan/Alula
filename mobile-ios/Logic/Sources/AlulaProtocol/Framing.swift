private let last: UInt8 = 0
private let more: UInt8 = 1
private let content: UInt8 = 2
private let have: UInt8 = 3

/// An encrypted message holds 65535 bytes, 16 of them the tag, and ours start with a flag.
public let maxSegmentContent = maxNoiseMessage - tagLength - 1
public let appMessageLimit = 1024 * 1024
public let computerMessageLimit = 4 * 1024 * 1024

/// Splits the JSON of one message. Throws `ProtocolError.messageTooLong` beyond `limit`.
public func splitMessage(
    _ json: [UInt8],
    limit: Int = appMessageLimit,
    contentSize: Int = maxSegmentContent
) throws(ProtocolError) -> [[UInt8]] {
    guard json.count <= limit else { throw .messageTooLong }
    return stride(from: 0, to: json.count, by: contentSize).map { start in
        let end = min(start + contentSize, json.count)
        return [end < json.count ? more : last] + json[start..<end]
    }
}

/// Puts segments together again. Throws on anything the protocol says to disconnect for.
public final class MessageJoiner {
    private let limit: Int
    private var joined: [UInt8] = []

    public init(limit: Int = computerMessageLimit) {
        self.limit = limit
    }

    /// Between two messages, where the content of a file may come.
    public var isEmpty: Bool { joined.isEmpty }

    /// Returns the message once it is complete.
    public func add(_ segment: [UInt8], protobufAppend: Bool = false, zstd: Bool = false) throws(ProtocolError) -> JSONValue? {
        guard let flag = segment.first, flag == last || flag == more else { throw .unknownFlag }
        let content = segment.dropFirst()
        if flag == more && content.isEmpty { throw .emptySegment }
        guard content.count <= limit - joined.count else { throw .messageTooLong }
        joined += content
        if flag == more { return nil }
        defer { joined = [] }
        return try decodeFrame(joined, limit: limit, protobufAppend: protobufAppend, zstd: zstd)
    }
}

/// What a connection for files has besides messages.
public enum FileSegment: Equatable, Sendable {
    /// Goes on after the one before.
    case content([UInt8])
    /// The receiver has this many bytes from the beginning.
    case have(Int64)
}

/// Nil for a part of a message. Throws on what the protocol does not have.
public func readFileSegment(_ segment: [UInt8]) throws(ProtocolError) -> FileSegment? {
    switch segment.first {
    case content:
        guard segment.count > 1 else { throw .emptySegment }
        return .content(Array(segment.dropFirst()))
    case have:
        guard segment.count == 9, segment[1] < 128 else { throw .unknownFlag }
        return .have(segment.dropFirst().reduce(0) { $0 << 8 | Int64($1) })
    default:
        return nil
    }
}

/// `data` has at most `maxSegmentContent` bytes, and at least one.
public func writeContent(_ data: [UInt8]) -> [UInt8] {
    [content] + data
}

public func writeHave(_ count: Int64) -> [UInt8] {
    [have] + (0..<8).map { UInt8(truncatingIfNeeded: count >> (56 - 8 * $0)) }
}
