private let last: UInt8 = 0
private let more: UInt8 = 1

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

    /// Returns the message once it is complete.
    public func add(_ segment: [UInt8]) throws(ProtocolError) -> JSONValue? {
        guard let flag = segment.first, flag == last || flag == more else { throw .unknownFlag }
        let content = segment.dropFirst()
        if flag == more && content.isEmpty { throw .emptySegment }
        guard content.count <= limit - joined.count else { throw .messageTooLong }
        joined += content
        if flag == more { return nil }
        defer { joined = [] }
        return try parseJson(joined)
    }
}
