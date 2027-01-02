package io.github.bitdan.alula.platform

import io.github.bitdan.alula.connection.QuicFrame
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class QuicFrameTest {
    @Test
    fun readsExactlyOneFrame() {
        val bytes = ByteArrayOutputStream()
        val output = DataOutputStream(bytes)
        val largest = ByteArray(65535) { it.toByte() }
        QuicFrame.write(output, byteArrayOf(42))
        QuicFrame.write(output, largest)
        assertArrayEquals(byteArrayOf(0, 1, 42, -1, -1), bytes.toByteArray().copyOf(5))
        val input = DataInputStream(bytes.toByteArray().inputStream())
        assertArrayEquals(byteArrayOf(42), QuicFrame.read(input))
        assertArrayEquals(largest, QuicFrame.read(input))
    }

    @Test
    fun rejectsInvalidLengthsAndTruncation() {
        val output = DataOutputStream(ByteArrayOutputStream())
        for (size in listOf(0, 65536)) {
            assertThrows(IllegalArgumentException::class.java) { QuicFrame.write(output, ByteArray(size)) }
        }
        for (bytes in listOf(byteArrayOf(0), byteArrayOf(0, 0), byteArrayOf(0, 2, 1))) {
            assertThrows(IOException::class.java) { QuicFrame.read(DataInputStream(bytes.inputStream())) }
        }
    }
}
