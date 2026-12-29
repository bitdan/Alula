package io.github.bitdan.alula.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class TransferSizeTest {
    @Test fun percentWaitsForConfirmation() {
        assertEquals(0, transferPercent(12, 0))
        assertEquals(40, transferPercent(400, 1000))
        assertEquals(99, transferPercent(Long.MAX_VALUE, Long.MAX_VALUE))
        assertEquals(99, transferPercent(101, 100))
    }

    @Test fun binaryUnits() {
        assertEquals("0 B", transferSize(0))
        assertEquals("1023 B", transferSize(1023))
        assertEquals("1.0 KiB", transferSize(1024))
        assertEquals("1.2 KiB", transferSize(1280))
        assertEquals("1.5 MiB", transferSize(1572864))
        assertEquals("1.0 GiB", transferSize(1L shl 30))
    }
}
