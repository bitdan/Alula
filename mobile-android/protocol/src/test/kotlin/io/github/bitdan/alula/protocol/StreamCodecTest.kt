package io.github.bitdan.alula.protocol

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class StreamCodecTest {
    @Test fun sharedVectors() {
        for (sample in Examples.read("stream").list()) {
            val frame = hex(sample.fields()["frame"].text())
            val proto = frame[1].toInt() != 2
            val compressed = frame[1].toInt() != 1
            val segments = splitMessage(frame, contentSize = 5)
            val joiner = MessageJoiner()
            segments.dropLast(1).forEach { assertNull(joiner.add(it, proto, compressed)) }
            assertEquals(sample.fields()["expected"], joiner.add(segments.last(), proto, compressed))

            fun reject(bytes: ByteArray, p: Boolean = true, z: Boolean = true, limit: Int = COMPUTER_MESSAGE_LIMIT) {
                assertFails(ProtocolError.UnknownFlag) { MessageJoiner(limit).add(byteArrayOf(0) + bytes, p, z) }
            }
            if (proto) reject(frame, p = false)
            if (compressed) {
                reject(frame, z = false)
                reject(frame, limit = frame.size)
                reject(frame + frame.copyOfRange(2, frame.size))
            }
            reject(frame + byteArrayOf(0))
            reject(frame.copyOf(frame.size - 1))
            reject(frame.copyOf().apply { this[1] = 4 })
        }
    }
}
