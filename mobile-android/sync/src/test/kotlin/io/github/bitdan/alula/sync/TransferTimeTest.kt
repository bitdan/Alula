package io.github.bitdan.alula.sync

import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TransferTimeTest {
    @Test fun localMidnightDependsOnTheSelectedZone() {
        val midnight = 1_767_283_200_000L
        val shanghai = ZoneId.of("Asia/Shanghai")
        val utc = ZoneId.of("UTC")
        assertEquals("00:00", transferClock(midnight, shanghai))
        assertEquals("16:00", transferClock(midnight, utc))
        assertEquals("2026-01-02", transferDivider(midnight, null, shanghai))
        assertEquals("2026-01-02", transferDivider(midnight, midnight - 1, shanghai))
        assertNull(transferDivider(midnight, midnight - 1, utc))
    }

    @Test fun skippedAndRepeatedHoursStayOnTheSameDay() {
        val zone = ZoneId.of("America/New_York")
        val spring = 1_772_953_200_000L
        assertEquals("01:59", transferClock(spring - 1, zone))
        assertEquals("03:00", transferClock(spring, zone))
        assertNull(transferDivider(spring, spring - 1, zone))
        val autumn = 1_793_511_000_000L
        val later = autumn + 3_600_000
        assertEquals("01:30", transferClock(autumn, zone))
        assertEquals("01:30", transferClock(later, zone))
        assertNull(transferDivider(later, autumn, zone))
    }

    @Test fun sameClockOnDifferentSidesOfTheDateLineChangesTheDivider() {
        val midnight = 1_767_261_600_000L
        val west = ZoneId.of("Pacific/Honolulu")
        val east = ZoneId.of("Pacific/Kiritimati")
        assertEquals("00:00", transferClock(midnight, west))
        assertEquals("00:00", transferClock(midnight, east))
        assertEquals("2026-01-01", transferDivider(midnight, midnight - 1, west))
        assertEquals("2026-01-02", transferDivider(midnight, midnight - 1, east))
        assertNull(transferDivider(midnight, midnight - 1, ZoneId.of("UTC")))
    }

    @Test fun switchingToAHalfHourDstZoneUsesTheOffsetAtEachInstant() {
        val jump = 1_791_041_400_000L
        val zone = ZoneId.of("Australia/Lord_Howe")
        assertEquals("01:59", transferClock(jump - 1, zone))
        assertEquals("02:30", transferClock(jump, zone))
        assertNull(transferDivider(jump, jump - 1, zone))
    }
}
