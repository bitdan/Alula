package io.github.bitdan.alula.protocol

/** What the protocol says to disconnect for. */
public enum class ProtocolError {
    BadKey,
    HandshakeFailed,
    DecryptionFailed,
    NoncesUsedUp,
    UnknownFlag,
    EmptySegment,
    MessageTooLong,
    NotJson,
}

public class ProtocolException(public val error: ProtocolError) : Exception(error.name)
