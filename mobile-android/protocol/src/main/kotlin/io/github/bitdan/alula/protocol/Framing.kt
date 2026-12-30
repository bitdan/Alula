package io.github.bitdan.alula.protocol

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import kotlinx.serialization.json.JsonElement

private const val LAST: Byte = 0
private const val MORE: Byte = 1
private const val CONTENT: Byte = 2
private const val HAVE: Byte = 3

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

    /** Between two messages, where the content of a file may come. */
    public val isEmpty: Boolean get() = joined.size() == 0

    /** Returns the message once it is complete. */
    public fun add(segment: ByteArray, protobufAppend: Boolean = false, zstd: Boolean = false): JsonElement? {
        val flag = segment.firstOrNull()
        if (flag != LAST && flag != MORE) throw ProtocolException(ProtocolError.UnknownFlag)
        val length = segment.size - 1
        if (flag == MORE && length == 0) throw ProtocolException(ProtocolError.EmptySegment)
        if (length > limit - joined.size()) throw ProtocolException(ProtocolError.MessageTooLong)
        joined.write(segment, 1, length)
        if (flag == MORE) return null
        val json = joined.toByteArray()
        joined.reset()
        return decodeFrame(json, limit, protobufAppend, zstd)
    }
}

/** What a connection for files has besides messages. */
public sealed interface FileSegment {
    /** Goes on after the one before. */
    public class Content(public val data: ByteArray) : FileSegment

    /** The receiver has this many bytes from the beginning. */
    public data class Have(val count: Long) : FileSegment
}

/** Null for a part of a message. Throws on what the protocol does not have. */
public fun readFileSegment(segment: ByteArray): FileSegment? = when (segment.firstOrNull()) {
    CONTENT -> if (segment.size > 1) FileSegment.Content(segment.copyOfRange(1, segment.size)) else throw ProtocolException(ProtocolError.EmptySegment)
    HAVE -> {
        val count = if (segment.size == 1 + Long.SIZE_BYTES) ByteBuffer.wrap(segment, 1, Long.SIZE_BYTES).long else -1
        if (count < 0) throw ProtocolException(ProtocolError.UnknownFlag)
        FileSegment.Have(count)
    }
    else -> null
}

/** [data] has at most [MAX_SEGMENT_CONTENT] bytes, and at least one. */
public fun writeContent(data: ByteArray): ByteArray = byteArrayOf(CONTENT) + data

public fun writeHave(count: Long): ByteArray = ByteBuffer.allocate(1 + Long.SIZE_BYTES).put(HAVE).putLong(count).array()
