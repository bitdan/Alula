/// What the protocol says to disconnect for.
public enum ProtocolError: Error, Equatable {
    case badKey
    case handshakeFailed
    case decryptionFailed
    case noncesUsedUp
    case unknownFlag
    case emptySegment
    case messageTooLong
    case notJson
}
