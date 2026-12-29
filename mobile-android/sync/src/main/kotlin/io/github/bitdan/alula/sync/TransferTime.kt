package io.github.bitdan.alula.sync

import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

private val clock = DateTimeFormatter.ofPattern("HH:mm", Locale.ROOT)

public fun transferClock(at: Long, zone: ZoneId = ZoneId.systemDefault()): String =
    clock.format(Instant.ofEpochMilli(at).atZone(zone))

/** Pass the preceding record in conversation order, even when the list is drawn in reverse. */
public fun transferDivider(at: Long, previous: Long?, zone: ZoneId = ZoneId.systemDefault()): String? {
    val day = Instant.ofEpochMilli(at).atZone(zone).toLocalDate()
    if (previous != null && day == Instant.ofEpochMilli(previous).atZone(zone).toLocalDate()) return null
    return day.toString()
}
