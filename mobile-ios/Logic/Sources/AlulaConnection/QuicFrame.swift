/// A stream starts with ChannelKind.rawValue, followed by length-prefixed Noise messages.
public enum QuicFrame {
    public enum Invalid: Error { case length }

    public static func encode(_ bytes: [UInt8]) throws -> [UInt8] {
        guard let count = UInt16(exactly: bytes.count), count > 0 else { throw Invalid.length }
        return [UInt8(count >> 8), UInt8(truncatingIfNeeded: count)] + bytes
    }

    public static func length(_ header: [UInt8]) throws -> Int {
        guard header.count == 2 else { throw Invalid.length }
        let count = Int(header[0]) << 8 | Int(header[1])
        guard count > 0 else { throw Invalid.length }
        return count
    }
}
