package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FramingTest {
    private fun bytes(vararg values: Int) = values.map { it.toByte() }.toByteArray()

    @Test
    fun splitsAndJoinsAcrossCharacters() {
        val message = JsonObject(mapOf("text" to JsonPrimitive("分段😀".repeat(40000))))
        val segments = splitMessage(message.toString().toByteArray())
        assertTrue(segments.size > 1)
        assertEquals(MAX_SEGMENT_CONTENT + 1, segments.maxOf { it.size })
        val joiner = MessageJoiner(APP_MESSAGE_LIMIT)
        segments.dropLast(1).forEach { assertNull(joiner.add(it)) }
        assertEquals(message, joiner.add(segments.last()))
    }

    @Test
    fun joinsOneMessageAfterAnother() {
        val joiner = MessageJoiner(4)
        repeat(3) {
            assertNull(joiner.add(bytes(1, 0x5b, 0x31)))
            assertEquals(json("[1]"), joiner.add(bytes(0, 0x5d)))
        }
    }

    @Test
    fun refusesWhatTheProtocolSaysToDisconnectFor() {
        fun add(vararg values: Int) = MessageJoiner(4).add(bytes(*values))
        assertFails(ProtocolError.UnknownFlag) { add(2, 0x7b) }
        assertFails(ProtocolError.UnknownFlag) { add() }
        assertFails(ProtocolError.EmptySegment) { add(1) }
        assertFails(ProtocolError.NotJson) { add(0, 0x7b) }
        assertFails(ProtocolError.NotJson) { add(0) }
        assertFails(ProtocolError.NotJson) { add(0, 0x22, 0xff, 0x22) }
        assertFails(ProtocolError.MessageTooLong) { add(1, 1, 2, 3, 4, 5) }
        val joiner = MessageJoiner(4)
        joiner.add(bytes(1, 1, 2, 3))
        assertFails(ProtocolError.MessageTooLong) { joiner.add(bytes(1, 4, 5)) }
    }

    @Test
    fun sendsUpToTheLimit() {
        assertEquals(17, splitMessage(ByteArray(APP_MESSAGE_LIMIT)).size)
        assertFails(ProtocolError.MessageTooLong) { splitMessage(ByteArray(APP_MESSAGE_LIMIT + 1)) }
    }

    @Test
    fun takesNothingButJson() {
        for (text in listOf("abc", "{\"a\":abc}", "{a:1}", "[1,]", "[1", "01", "NaN", "[1] 2", "'a'", "[".repeat(100_000))) {
            assertFails(ProtocolError.NotJson) { json(text) }
        }
        for (text in listOf("{}", "[true,false,null,-1.5e+3,\"\\u4e2d/\"]", " 1 ")) json(text)
    }

    @Test
    fun carriesTheContentOfFiles() {
        val content = readFileSegment(writeContent(byteArrayOf(7, 8))) as FileSegment.Content
        assertArrayEquals(byteArrayOf(7, 8), content.data)
        assertArrayEquals(hex("030000000080000001"), writeHave(2_147_483_649))
        assertEquals(FileSegment.Have(2_147_483_649), readFileSegment(hex("030000000080000001")))
        assertEquals(null, readFileSegment(hex("007b7d")))
        assertFails(ProtocolError.EmptySegment) { readFileSegment(byteArrayOf(2)) }
        for (broken in listOf("03", "0300000000000001", "03ffffffffffffffff")) assertFails(ProtocolError.UnknownFlag) { readFileSegment(hex(broken)) }
    }
}
