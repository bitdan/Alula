package io.github.bitdan.alula.protocol

import java.io.ByteArrayOutputStream
import kotlinx.serialization.json.JsonElement

private const val LAST: Byte = 0
private const val MORE: Byte = 1

/** An encrypted message holds 65535 bytes, 16 of them the tag, and ours start with a flag. */
public const val MAX_SEGMENT_CONTENT: Int = MAX_NOISE_MESSAGE - TAG_LENGTH - 1
public const val APP_MESSAGE_LIMIT: Int = 1024 * 1024
public const val COMPUTER_MESSAGE_LIMIT: Int = 4 * 1024 * 1024

/** Splits the JSON of one message. Throws [ProtocolError.MessageTooLong] beyond [limit]. */
public fun splitMessage(json: ByteArray, limit: Int = APP_MESSAGE_LIMIT, contentSize: Int = MAX_SEGMENT_CONTENT): List<ByteArray> {
    if (json.size > limit) throw ProtocolException(ProtocolError.MessageTooLong)
    return (json.indices step contentSize).map { start ->
        val end = minOf(start + contentSize, json.size)
        byteArrayOf(if (end < json.size) MORE else LAST) + json.copyOfRange(start, end)
    }
}

/** Puts segments together again. Throws on anything the protocol says to disconnect for. */
public class MessageJoiner(private val limit: Int = COMPUTER_MESSAGE_LIMIT) {
    private val joined = ByteArrayOutputStream()

    /** Returns the message once it is complete. */
    public fun add(segment: ByteArray): JsonElement? {
        val flag = segment.firstOrNull()
        if (flag != LAST && flag != MORE) throw ProtocolException(ProtocolError.UnknownFlag)
        val length = segment.size - 1
        if (flag == MORE && length == 0) throw ProtocolException(ProtocolError.EmptySegment)
        if (length > limit - joined.size()) throw ProtocolException(ProtocolError.MessageTooLong)
        joined.write(segment, 1, length)
        if (flag == MORE) return null
        val json = joined.toByteArray()
        joined.reset()
        return parseJson(json)
    }
}
