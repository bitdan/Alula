package io.github.bitdan.alula.ui

import java.time.Instant
import java.time.ZoneId
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class QuotaRowTest {
    private val now = Instant.parse("2026-01-01T15:00:00Z").toEpochMilli()
    private fun reset(minutes: Long?, use24Hours: Boolean = true) =
        quotaReset(minutes?.let { now + it * 60_000 }, now, Locale.US, use24Hours, ZoneId.of("Asia/Shanghai"))

    @Test fun hidesUnknownAndExpiredTimes() {
        assertNull(reset(null))
        assertNull(reset(-1))
        assertNull(reset(0))
    }

    @Test fun followsLocalCalendarAndClock() {
        assertEquals("23:30", reset(30))
        assertEquals("11:30 PM", reset(30, false))
        assertEquals("Fri 00:00", reset(60))
        assertEquals("Jan 8 23:00", reset(7 * 24 * 60))
    }
}
