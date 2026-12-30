package io.github.bitdan.alula.protocol

import com.github.luben.zstd.Zstd
import com.github.luben.zstd.ZstdException
import java.nio.charset.CharacterCodingException
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

private fun invalid(): Nothing = throw ProtocolException(ProtocolError.UnknownFlag)

internal class StreamReader(private val bytes: ByteArray, private var at: Int) {
    private fun byte(): Int = bytes.getOrNull(at++)?.toInt()?.and(255) ?: invalid()

    fun integer(tag: Int): Long {
        if (byte() != tag) invalid()
        var value = 0L
        for (shift in 0..49 step 7) {
            val b = byte()
            if (shift == 49 && b > 15 || shift != 0 && b == 0) invalid()
            value = value or ((b and 127).toLong() shl shift)
            if (b < 128) return value
        }
        invalid()
    }

    fun string(tag: Int): String {
        val length = integer(tag)
        if (length > bytes.size - at) invalid()
        val start = at
        at += length.toInt()
        return try {
            bytes.decodeToString(start, at, throwOnInvalidSequence = true)
        } catch (_: CharacterCodingException) {
            invalid()
        }
    }

    fun read(): JsonElement {
        val delta = TextAppend(this)
        if (at != bytes.size) invalid()
        return buildJsonObject {
            put("t", "event")
            put("event", "entries")
            put("data", buildJsonObject {
                put("session", delta.session)
                put("gen", delta.gen)
                put("rev", delta.rev)
                put("reset", false)
                put("entries", buildJsonArray {})
                put("append", buildJsonArray {
                    add(buildJsonObject {
                        put("id", delta.id)
                        put("base", delta.base)
                        put("rev", delta.entryRev)
                        put("text", delta.text)
                    })
                })
            })
        }
    }
}

private fun inflate(frame: ByteArray, limit: Int): ByteArray {
    val size = frame.size - 2
    if (size < 6 || !frame.copyOfRange(2, 6).contentEquals(byteArrayOf(0x28, -75, 0x2f, -3)) ||
        (frame[6].toInt() and 3) != 0
    ) invalid()
    try {
        val n = Zstd.getFrameContentSize(frame, 2, size)
        if (n < 1 || n > limit || Zstd.findFrameCompressedSize(frame, 2, size) != size.toLong()) invalid()
        val out = ByteArray(n.toInt())
        if (Zstd.decompressByteArray(out, 0, out.size, frame, 2, size) != n) invalid()
        return out
    } catch (_: ZstdException) {
        invalid()
    }
}

internal fun decodeFrame(bytes: ByteArray, limit: Int, protobufAppend: Boolean, zstd: Boolean): JsonElement {
    if (bytes.firstOrNull() != (-1).toByte()) return parseJson(bytes)
    val flags = bytes.getOrNull(1)?.toInt() ?: invalid()
    if (flags !in 1..3 || flags != 2 && !protobufAppend || flags != 1 && !zstd) invalid()
    if (flags == 1) return StreamReader(bytes, 2).read()
    val raw = inflate(bytes, minOf(limit, COMPUTER_MESSAGE_LIMIT))
    if (flags == 3) return StreamReader(raw, 0).read()
    val json = parseJson(raw)
    if (raw.size > MAX_SEGMENT_CONTENT && json.fields()["t"].text() == "batch") invalid()
    return json
}
